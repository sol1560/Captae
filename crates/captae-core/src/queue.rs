//! 核心对象 `Core` 和下载队列调度。
//!
//! 调度规则照设计稿：
//! - 同时下载数 = 设置里的并发数；按优先级 `pri` 从小到大占位
//! - 用户手动开始的（粘贴链接、点「马上开始」、重试）带 `boost`，不排队，并发满时临时 +1
//! - 插件嗅探来的进入队尾排队
//! - 暂停 = 结束子进程但保留已下载部分；继续 = 重新入队，yt-dlp / aria2 用 `-c` 续传，M3U8 跳过已有分片

use crate::config::{Paths, Settings};
use crate::detect::{self, Kind};
use crate::engine::{aria2, hls, ytdlp, Ctx};
use crate::flow::{self, Ask, Turn};
use crate::library::{Library, NewAsset};
use crate::login;
use crate::model::*;
use crate::presets::{Preset, Step};
use crate::sniff::Sniffed;
use crate::tools::Toolbox;
use crate::tr;
use crate::util::{clock, mb, now_ms};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{broadcast, Notify};
use tokio_util::sync::CancellationToken;

pub(crate) struct Running {
    cancel: CancellationToken,
    pick: Arc<Notify>,
    /// 录直播「停止并保存」：让录制的进程收尾（不是取消，录到的部分照常整理、入库）
    finish: CancellationToken,
}

pub struct Inner {
    pub paths: Paths,
    pub(crate) settings: RwLock<Settings>,
    pub(crate) tools: RwLock<Toolbox>,
    sidecar_dir: Option<PathBuf>,
    /// 外部程序怎么找、能不能跑（桌面端 / Android / iOS，见 `tools::Runner`）。设置变了重建 Toolbox 时带上
    runner: Arc<dyn crate::tools::Runner>,
    /// 共用的 HTTP 客户端和建它时的代理设置；代理变了就换新的（见 `Core::http`）
    http: RwLock<(crate::net::Effective, reqwest::Client)>,
    /// 带内网地址检查的那一个（`Core::http_for(true)`），用到时才建
    http_guarded: RwLock<Option<(crate::net::Effective, reqwest::Client)>>,
    /// 服务器模式（`Core::open_server`）：默认不读本机和内网的地址，直链用自己的下载器（见 `Core::block_internal`）
    server: bool,
    pub lib: Library,
    jobs: Mutex<BTreeMap<JobId, Job>>,
    /// 刚从 `jobs` 里拿掉的，见 `JobHandle::snapshot`。只留最近的几十个
    gone: Mutex<BTreeMap<JobId, Job>>,
    running: Mutex<HashMap<JobId, Running>>,
    next_id: AtomicU64,
    pub(crate) tx: broadcast::Sender<Event>,
    wake: Notify,
    pub(crate) presets: RwLock<Vec<Preset>>,
    pub(crate) sniffed: Mutex<Vec<Sniffed>>,
    pub(crate) tasks: crate::tasks::Tasks,
    /// 这个 Core 管着 queue.json（恢复过队列的那个，也就是常驻的桌面端）。命令行、MCP 在桌面端没开时临时起的
    /// Core 不写它，否则会用自己的几个任务把桌面端保存的未完成任务和最近完成的记录整个覆盖掉
    owns_queue: bool,
    /// 正在从 queue.json 恢复：这期间不写盘（见 restore_queue）
    restoring: AtomicBool,
    /// 点「重新打开」装 Captae 的更新之前停下来、等新版打开后接着下的任务（`hold_for_update`）。
    /// 写进 queue.json 那一条的 `held`：任务编号每次打开都重新排（恢复时逐条 `add`），所以记号跟着任务走，不记编号
    held: Mutex<std::collections::HashSet<JobId>>,
    /// `held` 里从 queue.json 恢复出来的那些（恢复时省掉了「点继续接着下」，不接着下时 release_held 补上）
    restored: Mutex<std::collections::HashSet<JobId>>,
    /// 有人能弹窗口问用户存到哪（`set_asks_dir`，只有桌面端开）
    asks_dir: AtomicBool,
    /// 每个任务结束时通知等待者（agent 的同步下载调用）
    done: Mutex<HashMap<JobId, Vec<tokio::sync::oneshot::Sender<Job>>>>,
    /// 登录窗口的存储（桌面端接上；命令行、MCP 自己起的进程没有）
    login_store: RwLock<Option<Arc<dyn login::Store>>>,
    /// 在 Captae 里登录过 / 验证过的网站（logins.json，只有网站和时间）
    logins: Mutex<login::Logins>,
    /// 素材库 AI 分类：等用户确认的整理结果、自动归类排队（categorize.rs）
    pub(crate) categorize: crate::categorize::State,
    /// 订阅里正在查的那几个、直播间上次看到的样子（subs.rs、live.rs）
    pub(crate) subs_busy: Arc<Mutex<std::collections::HashSet<i64>>>,
    pub(crate) live: crate::live::State,
    /// 搜画面：模型下载的进度、读进内存的向量、后台队列的把手（vision/）
    pub(crate) vision: crate::vision::State,
    /// 设置、队列、登录记录、预设存在哪：数据目录里的文件，还是素材库里（服务器模式，state.rs）
    pub(crate) state: crate::state::State,
    /// 下完的文件存到哪：本地卷，还是对象存储（服务器模式下由环境变量打开，storage/）
    pub(crate) storage: crate::storage::Storage,
}

#[derive(Clone)]
pub struct Core(pub Arc<Inner>);

impl std::ops::Deref for Core {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

#[derive(Clone)]
pub struct JobHandle {
    pub id: JobId,
    core: Core,
}

impl JobHandle {
    pub fn update<R>(&self, f: impl FnOnce(&mut Job) -> R) -> Option<R> {
        let (r, snap) = {
            let mut jobs = self.core.jobs.lock().unwrap();
            let j = jobs.get_mut(&self.id)?;
            let r = f(j);
            (r, j.clone())
        };
        let _ = self.core.tx.send(Event::Job { job: Box::new(snap) });
        Some(r)
    }
    /// 任务现在的样子。刚被取消、移除时也问得到（给拿掉那一刻的）：取消只是请它停，正在跑的那一段要到下一个 await 才停下来，这中间还会来问。
    /// 以前这里直接 panic，还握着 `jobs` 的锁，之后谁碰队列谁跟着 panic，碰到界面线程整个 Captae 就没了（1.1.0 发版前在 Windows 上取消 M3U8 时测到）
    pub fn snapshot(&self) -> Job {
        let j = self.core.jobs.lock().unwrap().get(&self.id).cloned();
        j.or_else(|| self.core.gone.lock().unwrap().get(&self.id).cloned()).expect("job exists")
    }
    /// 马上把队列存进 queue.json（录直播开始写文件时：Captae 中途退出，下次打开要知道录到了哪）
    pub fn persist(&self) {
        self.core.persist_queue();
    }
}

pub struct Options {
    pub paths: Paths,
    /// 随包附带的 yt-dlp / ffmpeg / aria2 所在目录
    pub sidecar_dir: Option<PathBuf>,
    /// 恢复上次没下完的任务。只有常驻的桌面端传 true，它同时会每天检查一次下载引擎有没有新版
    pub restore: bool,
}

/// 视频号的任务：MediaInfo.extractor 记成这个，下载那一步走 run_channels
const CHANNELS: &str = "wechat_channels";

/// 视频号存的解析结果用多久（视频地址带的 token 会过期，过了就重新解析）
const CHANNELS_URL_FRESH_SECS: u64 = 1800;

/// 素材库里的这条素材是不是这个任务要下的那条视频（见 `same_download`）：
/// 来源是同一个链接，而且时长对得上（多视频帖子里的几条是同一个链接，时长两边都知道时差在 1.5 秒以内才算）。
/// `full`：去掉过赞助片段的素材，原来的视频多长
fn same_video(a: &crate::library::Asset, job: &Job, full: Option<f64>) -> bool {
    let norm = |u: &str| detect::canonical(u).trim_end_matches('/').to_string();
    let want = norm(&job.url);
    let same_url = [a.url.as_str(), a.page.as_str()].into_iter().any(|u| !u.is_empty() && norm(u) == want);
    let dur = job.meta.as_ref().and_then(|m| m.duration);
    same_url && !matches!((full.or(a.duration), dur), (Some(x), Some(y)) if (x - y).abs() > 1.5)
}

/// 素材的清晰度是不是这个任务要的那一档。`side` 是这次该拿到的画面短边（`ytdlp::wanted_side`），两边有一边不知道就不比。
/// 原来不比：先下了 1080p 再选 480p，拿到的还是 1080p；先下了 480p 再要最高清晰度，拿到的还是 480p（2026-12-24 发 1.0 前补测发现）。
/// 没选清晰度时比这次能拿到的还清楚也行（上次带着登录状态下的）。网站报的宽高和文件里的会差几个像素
fn same_quality(a: &crate::library::Asset, req: &AddRequest, side: Option<u32>) -> bool {
    let (Some(w), Some(h), Some(want)) = (a.width, a.height, side.filter(|_| !req.audio_only)) else { return true };
    crate::pick::same_side(w.min(h), want, ytdlp::picked_side(req))
}

/// 这个任务要去掉的赞助片段：查到的标注，和查的是哪几种（`Core::sponsor_marks`）
struct Skip {
    marks: Vec<crate::sponsor::Mark>,
    kinds: Vec<String>,
}

/// 任务上记下去掉了几处、多少秒（界面照着写「去掉了 1:32 赞助」，`preview_after` 核对时长也看它）。一处都没剪的不记
fn note_sponsor(h: &JobHandle, c: &crate::sponsor::Cuts) {
    if c.count() > 0 {
        h.update(|j| j.sponsor = Some(crate::model::SponsorCut { n: c.count(), secs: c.removed() }));
    }
}

/// 视频号重新解析以后：和上次解析的是同一个文件（同一个视频、同一档）就留着上次没下完的，接着下；
/// 不是（换了档位、上次的解析结果没了）就删掉上次下的（没下完的、下完还没解开的），清掉 path 换新名字。
/// 任务没完成、没进素材库时 path 上的文件是这个任务自己建的（unique_path 取的新名字），和取消时一样可以删
async fn channels_keep_or_drop(h: &JobHandle, info_json: &Path, new: &crate::channels::Video) {
    let old: Option<crate::channels::Video> = tokio::fs::read(info_json).await.ok().and_then(|b| serde_json::from_slice(&b).ok());
    if old.is_some_and(|o| crate::channels::same_file(&o.url, &new.url)) {
        return;
    }
    let snap = h.snapshot();
    let Some(p) = snap.path.filter(|_| snap.asset_id.is_none()) else { return };
    let _ = tokio::fs::remove_file(&p).await;
    let _ = tokio::fs::remove_file(format!("{}.aria2", p.display())).await;
    h.update(|j| j.path = None);
}

/// 原地解开视频号文件开头的加密（只读写开头 128KB）。开头已经是 ftyp（没加密、上次已经解过）不动，返回 false；
/// 先在内存里解，解出来开头是 ftyp 才写回（再落盘），不是就报错、文件不动。key 是 None（没加密）时只核对
fn decrypt_file(p: &Path, key: Option<u64>) -> Result<bool> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(p)?;
    let mut buf = vec![0u8; crate::isaac64::ENC_LEN];
    let mut n = 0;
    while n < buf.len() {
        let k = f.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    buf.truncate(n);
    let is_mp4 = |b: &[u8]| b.get(4..8) == Some(b"ftyp");
    if is_mp4(&buf) {
        return Ok(false);
    }
    let Some(key) = key else { bail!(tr!("视频号的视频解开以后不是视频，可能是加密的做法变了，暂时下不了")) };
    crate::isaac64::decrypt_prefix(&mut buf, key);
    if !is_mp4(&buf) {
        bail!(tr!("视频号的视频解开以后不是视频，可能是加密的做法变了，暂时下不了"));
    }
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&buf)?;
    f.sync_all()?;
    Ok(true)
}

/// 拖进窗口一次最多放进素材库几个新文件（文件夹里的一起算，本来就在库里的不算）
pub const IMPORT_MAX: usize = 500;
/// 往文件夹里找时最多看几项、往下几层：拖进来的是主目录这种大文件夹时不至于把整个硬盘翻一遍
const IMPORT_SCAN_MAX: usize = 20_000;
const IMPORT_DEPTH: usize = 12;

/// import_paths 的结果：放进去的、本来就在的（素材编号）；skipped：不是视频、声音、图片，或者读不了的文件；
/// unreadable：打不开的文件夹（没有权限）；more：到了上限（IMPORT_MAX 个新文件，或者找得太多），后面的没放
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ImportReport {
    pub added: Vec<i64>,
    pub existed: Vec<i64>,
    pub skipped: usize,
    pub unreadable: usize,
    pub more: bool,
}

/// macOS 的「包」：访达里看是一个文件，其实是文件夹（照片图库、Final Cut 资源库、App），不往里面找
fn is_package_dir(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|x| x.1.to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "app" | "bundle" | "framework" | "plugin" | "photoslibrary" | "photolibrary" | "fcpbundle" | "imovielibrary" | "tvlibrary" | "musiclibrary" | "logicx" | "band" | "aplibrary" | "prproj" | "drp" | "xcodeproj" | "xcworkspace" | "lrdata")
}

impl Core {
    /// 桌面端、命令行：外部程序照原来的方式找（`tools::DesktopRunner`）
    pub async fn open(o: Options) -> Result<Core> {
        Self::open_with(o, Arc::new(crate::tools::DesktopRunner)).await
    }

    /// 指定外部程序怎么找、能不能跑（手机端：Android 的原生库目录、iOS 的进程内实现，见 `tools::Runner`）
    pub async fn open_with(o: Options, runner: Arc<dyn crate::tools::Runner>) -> Result<Core> {
        Self::open_mode(o, runner, false, crate::storage::Config::Local).await
    }

    /// 服务器模式（放在公网上的网页版）：默认不读这台机器上和内网里的地址（云平台的元数据地址也在里面），
    /// 设置里的 `blockInternal` 可以改；直链不交给 aria2c（它自己跟着跳转走），用自己的下载器，yt-dlp、ffmpeg 从本机过滤代理出网（`net/gate.rs`）
    pub async fn open_server(o: Options, runner: Arc<dyn crate::tools::Runner>) -> Result<Core> {
        Self::open_mode(o, runner, true, crate::storage::Config::Local).await
    }

    /// 服务器模式，另外说明下完的文件存到哪（本地卷还是对象存储，`storage/`）
    pub async fn open_server_with(o: Options, runner: Arc<dyn crate::tools::Runner>, storage: crate::storage::Config) -> Result<Core> {
        Self::open_mode(o, runner, true, storage).await
    }

    async fn open_mode(o: Options, runner: Arc<dyn crate::tools::Runner>, server: bool, storage: crate::storage::Config) -> Result<Core> {
        o.paths.ensure()?;
        let lib = Library::open(&o.paths.db())?;
        // 服务器模式：设置、队列、登录记录、预设都在素材库里（旧的数据卷里那几个文件这时搬进去），别的照旧是文件
        let state = if server { crate::state::State::open_db(&lib, &o.paths)?.0 } else { crate::state::State::Files };
        let storage = crate::storage::Storage::open(&storage)?;
        if storage.is_remote() {
            crate::storage::ensure_schema(&lib)?;
        }
        let settings = state.settings(&lib, &o.paths);
        // 界面语言：这个进程里生成的任务记录、错误说法都用它（i18n.rs）
        crate::i18n::apply(&settings.language);
        // 服务器模式下设置里没指定语言（网页版的「跟随浏览器」）：页面上次告诉过服务器的语言记在 `server_kv` 的 `browser_lang`（服务器程序 `cmds.rs` 的 boot 记的）。
        // 要在恢复队列之前套上：恢复时写进任务记录的那几句（「…任务已恢复，点继续接着下」）才是对的语言，不然是容器的系统语言（英文）。
        // 表还没建（第一次启动）、没记过时照上面的来
        if server && settings.language.is_empty() {
            let noted = lib.with_db(|db| Ok(db.query_row("SELECT value FROM server_kv WHERE key = 'browser_lang'", [], |r| r.get::<_, String>(0)).ok())).ok().flatten();
            if let Some(l) = noted.as_deref().and_then(crate::i18n::Lang::parse) {
                crate::i18n::set(l);
            }
        }
        let tools = Toolbox::from_settings(&settings, o.sidecar_dir.clone(), Some(o.paths.data.clone())).with_runner(runner.clone());
        let presets = state.presets(&lib, &o.paths);
        let (tx, _) = broadcast::channel(1024);
        let eff = crate::net::effective(&settings);
        let http = crate::net::build_with(&eff);
        let logins = state.logins(&lib, &o.paths);
        if o.restore {
            // 上次异常退出留下的临时 cookies 文件（正常情况下用完就删了）。只删 10 分钟以前的：
            // 这时可能正好有插件宿主在自己读取信息，它的临时文件只用几秒
            login::sweep(&o.paths, std::time::Duration::from_secs(600));
        }
        // 录直播没整理就退出留下的原始数据（命令行按两次 Ctrl-C、录制中被结束）：7 天以前的删掉，
        // 桌面端 queue.json 里还等着整理的不删。桌面端、命令行、MCP 启动时都清一次，放到后台线程，不耽误启动
        {
            let p = o.paths.clone();
            tokio::task::spawn_blocking(move || crate::recordings::sweep(&p, crate::recordings::KEEP));
        }
        let core = Core(Arc::new(Inner {
            paths: o.paths,
            settings: RwLock::new(settings),
            tools: RwLock::new(tools),
            sidecar_dir: o.sidecar_dir,
            runner,
            http: RwLock::new((eff, http)),
            http_guarded: RwLock::new(None),
            server,
            lib,
            jobs: Mutex::new(BTreeMap::new()),
            gone: Mutex::new(BTreeMap::new()),
            running: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            tx,
            wake: Notify::new(),
            presets: RwLock::new(presets),
            sniffed: Mutex::new(vec![]),
            tasks: crate::tasks::Tasks::default(),
            owns_queue: o.restore,
            restoring: AtomicBool::new(false),
            held: Mutex::new(std::collections::HashSet::new()),
            restored: Mutex::new(std::collections::HashSet::new()),
            asks_dir: AtomicBool::new(false),
            done: Mutex::new(HashMap::new()),
            login_store: RwLock::new(None),
            logins: Mutex::new(logins),
            categorize: Default::default(),
            subs_busy: Default::default(),
            live: Default::default(),
            vision: Default::default(),
            state,
            storage,
        }));
        if core.storage.is_remote() {
            // 对象存储：取新文件名时，库里记着在对象存储里的路径也算有人用着（本地那一份传完就删了）
            let weak = Arc::downgrade(&core.0);
            let p = &core.paths;
            core.storage.claim_names(
                vec![p.movies.clone(), p.music.clone(), p.pictures.clone(), p.documents.clone()],
                Arc::new(move |path: &Path| weak.upgrade().is_some_and(|i| i.lib.with_db(|db| Ok(crate::storage::in_object_store(db, path))).unwrap_or(false))),
            );
        }
        if o.restore {
            core.restore_queue();
            // 每日检查新版 yt-dlp：桌面端（macOS 目录版）和 Android 完整版（zipapp，updater::Flavor）。iOS 不许在 App 里更新代码，不跑
            if matches!(core.runner.kind(), "desktop" | "android") {
                crate::updater::spawn_daily(core.clone());
            }
        }
        let c = core.clone();
        tokio::spawn(async move { c.scheduler().await });
        Ok(core)
    }

    /// 共用的 HTTP 客户端（M3U8、直链、自动更新、oEmbed），跟着代理设置走：设置里的代理或系统代理变了，就换一个新的客户端。
    /// 去读别人给的地址（链接、列表里写的地址、网页里读出来的地址）都用它：要拦内网地址时（`block_internal`）它带着检查。
    /// 主人自己在设置里填的地址（「AI 模型」的接口，常常就是本机的 Ollama）用 `http_trusted`
    pub fn http(&self) -> reqwest::Client {
        self.http_for(self.block_internal())
    }

    /// 不带内网地址检查的客户端：只给主人自己在设置里填的地址用，不要拿它去读链接
    pub fn http_trusted(&self) -> reqwest::Client {
        self.http_for(false)
    }

    /// `guard` 为真：带内网地址检查的客户端（`net::build_guarded`）。浏览器插件交来的地址不管什么模式都用它
    pub fn http_for(&self, guard: bool) -> reqwest::Client {
        let eff = crate::net::effective(&self.settings());
        if guard {
            if let Some((e, c)) = self.http_guarded.read().unwrap().as_ref() {
                if *e == eff {
                    return c.clone();
                }
            }
            let c = crate::net::build_guarded(&eff);
            *self.http_guarded.write().unwrap() = Some((eff, c.clone()));
            return c;
        }
        {
            let g = self.http.read().unwrap();
            if g.0 == eff {
                return g.1.clone();
            }
        }
        let c = crate::net::build_with(&eff);
        *self.http.write().unwrap() = (eff, c.clone());
        c
    }

    /// 「播放」「打开」能不能把这个路径交给系统的默认程序（桌面端 `open_path`）。返回解开符号链接以后的真路径
    /// 两条都要满足（2026-10 安全扫描 F5：原来什么路径都开，下到的文件扩展名又由服务器定，等于服务器挑程序来开它）：
    /// - 在素材库里（这个文件是一条素材，或者在复刻整站的文件夹里），或者在保存位置下面（设置里选的，影片、音乐、图片、文稿下的 Captae）；
    /// - 是视频、声音、图片、字幕、文字稿（txt、md、pdf）。`.html` 只认存下的网页那条素材和复刻整站里的定格版。
    /// 文件夹不开（macOS 的 .app 也是文件夹）：要看文件夹用「在访达中显示」
    pub fn openable(&self, path: &Path) -> Result<PathBuf> {
        let no = || anyhow!(tr!("Captae 只打开素材库里的视频、声音、图片和文稿"));
        let real = path.canonicalize().map_err(|_| anyhow!(tr!("文件不见了")))?;
        if !real.is_file() {
            return Err(no());
        }
        let asset = [real.as_path(), path].into_iter().find_map(|p| self.lib.by_path(p).ok().flatten());
        // 复刻整站：素材记的是文件夹，定格版在它里面
        let in_site = || real.ancestors().skip(1).any(|d| self.lib.by_path(d).ok().flatten().is_some_and(|a| a.kind == "site"));
        let ext = real.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if matches!(ext.as_str(), "html" | "htm") {
            return if asset.as_ref().is_some_and(|a| a.kind == "page") || in_site() { Ok(real) } else { Err(no()) };
        }
        if crate::detect::media_kind_of_ext(&ext) == "other" && !matches!(ext.as_str(), "txt" | "md" | "pdf") {
            return Err(no());
        }
        let s = self.settings();
        let roots = [Some(PathBuf::from(&s.save_dir)).filter(|p| p.is_absolute()), Some(self.paths.movies.clone()), Some(self.paths.music.clone()), Some(self.paths.pictures.clone()), Some(self.paths.documents.clone())];
        let under_root = roots.into_iter().flatten().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(&r));
        if asset.is_some() || under_root || in_site() {
            Ok(real)
        } else {
            Err(no())
        }
    }

    /// 是不是服务器模式（`open_server` 打开的）
    pub fn server_mode(&self) -> bool {
        self.server
    }

    /// 读链接前拦不拦本机和内网的地址：设置里写了 `blockInternal` 照写的，没写按模式（桌面端不拦，服务器模式拦）
    pub fn block_internal(&self) -> bool {
        self.settings.read().unwrap().block_internal.unwrap_or(self.server)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.tx.subscribe()
    }
    pub(crate) fn emit(&self, e: Event) {
        let _ = self.tx.send(e);
    }
    /// 界面上直接改了素材（标签等）之后通知各页面刷新。
    pub fn emit_library(&self) {
        self.emit(Event::Library);
    }
    /// 问一句要不要下载剪贴板里的视频链接（桌面端在复制后 1 分钟内被拿到前面时调，见 clipboard.rs）
    pub fn emit_clipboard(&self, url: String) {
        self.emit(Event::Clipboard { url });
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }
    pub fn set_settings(&self, s: Settings) -> Result<()> {
        let s = s.with_hint();
        self.state.save_settings(&self.lib, &self.paths, &s)?;
        crate::i18n::apply(&s.language);
        *self.tools.write().unwrap() = Toolbox::from_settings(&s, self.sidecar_dir.clone(), Some(self.paths.data.clone())).with_runner(self.runner.clone());
        *self.settings.write().unwrap() = s;
        self.wake.notify_one();
        Ok(())
    }
    /// 只改传入的字段（界面每次只发改动的那几项，避免拿旧快照把别的设置盖回去）。
    pub fn patch_settings(&self, patch: &serde_json::Value) -> Result<Settings> {
        let old = self.settings();
        let mut cur = serde_json::to_value(&old)?;
        if let (Some(c), Some(p)) = (cur.as_object_mut(), patch.as_object()) {
            for (k, v) in p {
                c.insert(k.clone(), v.clone());
            }
        }
        let mut s: Settings = serde_json::from_value(cur)?;
        // 密钥不在序列化出来的设置里（config.rs）：这次没改它就沿用原来的。
        // 但地址换成了另一家（协议、主机、端口有一样不同，比如从 DeepSeek 的预设换成 OpenAI 的）就不沿用：
        // 原来的密钥是给原来那家的，不能在测试连接、自动归类时发给新的地址。界面上密钥那一栏随之变空，填新的
        if patch.get("llmApiKey").is_none() {
            let moved = !old.llm_base_url.trim().is_empty() && crate::llm::origin(&s.llm_base_url) != crate::llm::origin(&old.llm_base_url);
            if !moved {
                s.llm_api_key = old.llm_api_key;
            }
        }
        // 换了地址或模型：原来测出的「能不能看图」不算数了
        if (patch.get("llmBaseUrl").is_some() || patch.get("llmModel").is_some()) && patch.get("llmVision").is_none() && (s.llm_base_url != old.llm_base_url || s.llm_model != old.llm_model) {
            s.llm_vision.clear();
        }
        let s = s.with_hint();
        self.set_settings(s.clone())?;
        self.emit(Event::Settings { settings: s.clone() });
        Ok(s)
    }
    /// 其他进程（CLI / MCP）改过 settings.json 时重新读取
    pub fn reload_settings(&self) {
        let s = self.state.settings(&self.lib, &self.paths);
        crate::i18n::apply(&s.language);
        *self.tools.write().unwrap() = Toolbox::from_settings(&s, self.sidecar_dir.clone(), Some(self.paths.data.clone())).with_runner(self.runner.clone());
        *self.settings.write().unwrap() = s;
    }
    pub fn toolbox(&self) -> Toolbox {
        self.toolbox_for(self.block_internal())
    }

    /// `guard` 为真：交给外部程序的地址先查内网（`net::guard_url` 看的就是这个开关）
    pub fn toolbox_for(&self, guard: bool) -> Toolbox {
        let mut t = self.tools.read().unwrap().clone();
        t.block_internal = guard;
        t
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.lock().unwrap().values().cloned().collect()
    }
    pub fn job(&self, id: JobId) -> Option<Job> {
        self.jobs.lock().unwrap().get(&id).cloned()
    }
    fn handle(&self, id: JobId) -> JobHandle {
        JobHandle { id, core: self.clone() }
    }

    // ------------------------------------------------------------------ 添加

    pub fn add(&self, mut req: AddRequest) -> Result<Job> {
        // 交来的是一段文字（App「分享」复制出来的、插件和 AI 助手原样转来的）：取出里面的链接（detect::pick_links）；
        // 有几条时不猜是哪一条，让调用方一次给一个（桌面端输入框自己会一条一条加）
        let links = detect::pick_links(&req.url);
        match links.len() {
            0 => {}
            1 => req.url = links.into_iter().next().unwrap_or_default(),
            n => bail!(tr!("这段文字里有{n}个链接，一次给一个", n = n)),
        }
        // 跳转包装（YouTube /redirect?q=…）、B 站语言前缀、Dropbox 分享页、Commons 文件页：先理顺（detect::canonical）
        req.url = detect::canonical(&req.url);
        // 微信视频号：第一次下之前要在桌面端看过说明（会用元宝账号、元宝账号有被封的先例、画质是预览档）。插件、AI 助手、命令行交来的也一样，不悄悄去解析
        if crate::channels::is_share(&req.url) && !self.settings().channels_ack {
            bail!(tr!("下载微信视频号之前，先在 Captae 的下载页里粘一次视频号链接，看完说明"));
        }
        let d = detect::detect(&req.url).ok_or_else(|| anyhow!(tr!("链接好像不完整，检查一下是不是少复制了开头的 https://")))?;
        // 插件放在请求头里的 Cookie 搬进 cookies（请求头会原样拼进 yt-dlp / aria2 的命令行参数）；写不进文件的丢掉
        let moved = login::take_cookie_header(&mut req.headers, &req.url);
        req.cookies.extend(moved);
        req.cookies.retain(login::Cookie::writable);
        // 预设里的下载参数。AI 助手交来的（origin 是 `agent:<客户端>`）只能用用户许 AI 用的预设：查在这里，download、preset_run、
        // 以后别的工具，哪条路进来的都管到（2026-10 安全扫描 F7、F9：原来只有 preset_run 自己查）。
        // 不存在的和不许用的回同一句话，试不出用户有哪些预设
        let from_agent = req.origin.as_deref().is_some_and(|o| o.starts_with("agent:"));
        let preset = match &req.preset {
            Some(n) if from_agent => Some(self.preset(n).filter(|p| p.agent).ok_or_else(|| anyhow!("PRESET_NOT_FOUND: {}", tr!("没有叫「{name}」的预设，或者用户没有允许 AI 使用它", name = n)))?),
            Some(n) => Some(self.preset(n).ok_or_else(|| anyhow!(tr!("没有叫「{name}」的预设", name = n)))?),
            None => None,
        };
        if let Some(p) = &preset {
            let had = (req.quality.clone(), req.format.clone(), req.audio_only);
            p.apply_download(&mut req);
            // 预设自己定了清晰度、格式：照预设的，不再是界面上点的那一路
            if had != (req.quality.clone(), req.format.clone(), req.audio_only) {
                req.stream = None;
            }
        }
        if req.stream.as_deref().is_some_and(|id| !ytdlp::stream_id_ok(id)) {
            bail!(tr!("不认识的格式编号"));
        }
        // 格式、清晰度只收认得的（2026-10 安全扫描 F1：这两样原样拼进任务的格式那一栏，AI 助手传什么就是什么）
        if let Some(f) = req.format.as_deref().filter(|f| *f != "保持原格式") {
            crate::ffmpeg::target(f)?;
        }
        if let Some(q) = req.quality.as_deref().filter(|q| crate::pick::quality(q).is_none()) {
            bail!(tr!("不认识的清晰度「{quality}」，写成 1080p、720p 这样", quality = q.chars().take(24).collect::<String>()));
        }
        if let Some(sec) = &req.section {
            sec.check().map_err(|m| anyhow!(m))?;
            if req.record_live {
                bail!(tr!("录直播不能只下一段，录完以后可以在素材库里剪"));
            }
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let min_pri = self.jobs.lock().unwrap().values().map(|j| j.pri).min().unwrap_or(0);
        let max_pri = self.jobs.lock().unwrap().values().map(|j| j.pri).max().unwrap_or(0);
        let url = url::Url::parse(&req.url)?;
        let name = url.path_segments().and_then(|mut s| s.next_back().map(str::to_string)).filter(|s| !s.is_empty()).unwrap_or_else(|| d.host.clone());
        let name = url::form_urlencoded::parse(format!("x={name}").as_bytes()).next().map(|(_, v)| v.to_string()).unwrap_or(name);
        let fmt = match (d.kind, req.audio_only) {
            (Kind::Hls, _) => "MP4".to_string(),
            (_, true) => req.format.clone().unwrap_or_else(|| "MP3".into()),
            (Kind::File, false) => {
                let src = d.ext.clone().unwrap_or_default().to_uppercase();
                match req.format.as_deref() {
                    Some(f) if f != "保持原格式" && !f.eq_ignore_ascii_case(&src) && detect::media_kind_of_ext(&src.to_lowercase()) == "video" => format!("{src} → {}", f.to_uppercase()),
                    _ => src,
                }
            }
            (Kind::Page, false) => {
                let f = req.format.clone().filter(|f| f != "保持原格式").unwrap_or_else(|| "MP4".into());
                match req.quality.as_deref() {
                    Some(q) if q != "最高可用" => format!("{f} · {q}"),
                    _ => f,
                }
            }
        };
        let fmt = match &req.preset {
            // 界面按「 · 」拆这一串，分隔符留在外面
            Some(p) => format!("{fmt} · {}", tr!("预设「{name}」", name = p)),
            None => fmt,
        };
        let fmt = match &req.section {
            Some(sec) => format!("{fmt} · {}", tr!("只下 {range}", range = sec.label())),
            None => fmt,
        };
        let from_sniff = req.from_sniff;
        let out_dir = req.output_dir.clone();
        let origin = req.origin.clone().unwrap_or_else(|| "ui".into());
        // 只有用户在界面上亲手开始的才插队；插件、AI 助手、命令行加进来的按顺序排
        // 手机上点的「发到电脑」（captae-remote 加进来的，origin 是 `remote:<手机名>`）也是用户亲手开始的
        let remote = origin.strip_prefix("remote:").map(str::to_string);
        let manual = !from_sniff && (origin == "ui" || origin == "extension" || remote.is_some());
        let untitled = d.kind == Kind::Page && req.page_title.is_none();
        // 只问用户自己点的（Captae 里、浏览器插件里）。订阅、AI 助手、手机、命令行加的没有人在窗口前面等着选，照设置里的保存位置
        let ask_dir = self.asks_dir.load(Ordering::SeqCst) && out_dir.is_none() && matches!(origin.as_str(), "ui" | "extension" | "clipboard") && self.settings.read().unwrap().ask_dir;
        let mut job = Job {
            id,
            untitled,
            from: remote,
            title: match d.kind {
                Kind::Page => req.page_title.clone().unwrap_or_else(|| tr!("{host} · 正在读取标题…", host = d.host)),
                // M3U8 的文件名通常是 index / master 这种，没有意义，有网页标题就用网页标题
                _ => req.page_title.clone().filter(|_| d.kind == Kind::Hls).unwrap_or(name),
            },
            src: detect::short_src(&req.url),
            url: req.url.clone(),
            plat: d.plat.map(str::to_string),
            eng: d.eng,
            fmt,
            dur: String::new(),
            thumb: None,
            audio: req.audio_only,
            size: 0.0,
            got: 0.0,
            speed: 0.0,
            state: if manual { JobState::Run } else { JobState::Queue },
            phase: Phase::Probe,
            pri: if manual { min_pri - 1 } else { max_pri + 1 },
            boost: manual,
            err: None,
            fail: None,
            choose: false,
            entries: vec![],
            ask_dir,
            out_dir,
            playlist: None,
            retry_at: None,
            auto_retries: 0,
            probe_args: vec![],
            needs_login: false,
            after_verify: false,
            live: false,
            rec: None,
            when: None,
            probe_at: None,
            done_at: None,
            log: vec![],
            segs: vec![],
            tries: vec![],
            vars: vec![],
            v_idx: 0,
            pick_until: None,
            merge: 0.0,
            storing: false,
            path: None,
            asset_id: None,
            tmp: None,
            section: req.section,
            sponsor: None,
            gallery: None,
            list_kind: None,
            req,
            meta: None,
        };
        // 队列状态由调度器决定，这里先放进排队；要先问存到哪的停着，选好了再排
        job.state = if ask_dir { JobState::Pause } else { JobState::Queue };
        job.log(match origin.as_str() {
            "extension" => tr!("来自浏览器插件：{url}", url = job.url),
            "clipboard" => tr!("来自剪贴板：{url}", url = job.url),
            o if o.starts_with("agent:") => tr!("来自 AI 助手（{client}）：{url}", client = &o[6..], url = job.url),
            o if o.starts_with("remote:") => tr!("来自{name}：{url}", name = &o[7..], url = job.url),
            _ => tr!("添加链接：{url}", url = job.url),
        });
        if let Some(f) = &job.req.folder {
            job.log(tr!("放进文件夹「{name}」", name = crate::util::safe_dir_name(f)));
        }
        if !job.req.cookies.is_empty() {
            job.log(tr!("浏览器插件带来了这个网站的登录状态（只给这次下载用，不保存）"));
        }
        self.jobs.lock().unwrap().insert(id, job.clone());
        self.emit(Event::Job { job: Box::new(job.clone()) });
        if ask_dir {
            self.emit(Event::AskDir { ids: vec![id], new: true });
        }
        self.persist_queue();
        self.wake.notify_one();
        if let Some(item) = job.req.sub_item {
            crate::subs::on_job_added(self, item, id as i64);
        }
        Ok(job)
    }

    /// 等任务结束（完成或失败），给 agent 的同步调用用。
    pub async fn wait(&self, id: JobId) -> Result<Job> {
        let rx = {
            let j = self.job(id).ok_or_else(|| anyhow!(tr!("没有这个任务")))?;
            // 播放列表停下来等选条目时也返回（调用方据此让用户选）
            if !j.state.is_active() || j.choose {
                return Ok(j);
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            self.done.lock().unwrap().entry(id).or_default().push(tx);
            rx
        };
        rx.await.map_err(|_| anyhow!(tr!("任务被取消了")))
    }

    // ------------------------------------------------------------------ 操作

    pub fn act(&self, id: JobId, a: JobAction) -> Result<()> {
        let (st, ask_dir) = self.job(id).map(|j| (j.state, j.ask_dir)).ok_or_else(|| anyhow!(tr!("没有这个任务")))?;
        // 还没选存到哪：继续、马上开始都是再问一次，选好了才开始
        if ask_dir && matches!(a, JobAction::Toggle | JobAction::Resume | JobAction::Now) {
            self.emit(Event::AskDir { ids: vec![id], new: false });
            return Ok(());
        }
        match a {
            JobAction::Toggle => return self.act(id, if st == JobState::Pause { JobAction::Resume } else { JobAction::Pause }),
            JobAction::Pause if st.is_active() => {
                // 录直播暂停没有意义：继续以后中间会缺一段（只给「停止并保存」和「取消」）
                if self.job(id).is_some_and(|j| j.state.is_active() && j.look().recording) {
                    return Err(anyhow!(tr!("录直播不能暂停：点「停止并保存」把录到的部分放进素材库，或者「取消」")));
                }
                self.pause_now(id, tr!("已暂停§任务记录"));
            }
            JobAction::Resume => {
                self.shift(id, Ask::Resume, |j| j.log(tr!("继续§任务记录")));
            }
            JobAction::Now => {
                self.shift(id, Ask::Now, |j| {
                    j.boost = true;
                    j.log(tr!("马上开始§任务记录"));
                });
            }
            JobAction::Up | JobAction::Down => {
                let mut jobs = self.jobs.lock().unwrap();
                let mut act: Vec<(i64, JobId)> = jobs.values().filter(|j| j.state.is_active()).map(|j| (j.pri, j.id)).collect();
                act.sort();
                if let Some(k) = act.iter().position(|(_, i)| *i == id) {
                    let other = if a == JobAction::Up { k.checked_sub(1) } else { Some(k + 1).filter(|x| *x < act.len()) };
                    if let Some(o) = other {
                        let (pa, pb) = (act[k].0, act[o].0);
                        jobs.get_mut(&id).unwrap().pri = pb;
                        jobs.get_mut(&act[o].1).unwrap().pri = pa;
                        let (x, y) = (jobs[&id].clone(), jobs[&act[o].1].clone());
                        drop(jobs);
                        self.emit(Event::Job { job: Box::new(x) });
                        self.emit(Event::Job { job: Box::new(y) });
                    }
                }
            }
            JobAction::Cancel | JobAction::Remove => {
                let j = self.drop_job(id);
                // 列表里还有同一个链接的任务（比如失败卡片上点「从现在开始录」刚加的那个）：中间目录按链接算，可能是它的
                let shared = j.as_ref().is_some_and(|j| self.jobs().iter().any(|o| o.url == j.url));
                if let Some(j) = j {
                    // 取消：删掉下到一半的。移除没下完的（失败的）也删：任务没了，直链下在保存位置的半个文件、
                    // 中间目录以后没有谁会接着用。下完的只是从列表里拿掉，不碰
                    if a == JobAction::Cancel || (j.state != JobState::Done && !shared) {
                        self.cleanup_partial(&j);
                    }
                    // 订阅加进来的、还没下完就拿掉了：订阅里那一条改回新的，能再下
                    if let Some(item) = j.req.sub_item.filter(|_| j.state != JobState::Done) {
                        crate::subs::on_job_removed(self, item);
                    }
                }
                self.done.lock().unwrap().remove(&id);
                self.emit(Event::JobRemoved { id });
            }
            JobAction::Retry => {
                self.shift(id, Ask::Retry, |j| {
                    // 图集重试（失败的、完成但有没下成的）：重新读一次帖子（图的地址可能过期了），已经下好的不再下（engine::gallery::existing）
                    if let Some(g) = j.gallery.clone() {
                        j.meta = None;
                        j.done_at = None;
                        j.when = None;
                        if g.failed > 0 && g.failed < g.n {
                            j.log(tr!("重新下没下成的 {n} 张", n = g.failed));
                        }
                    }
                    // 视频号：视频地址带的 token 会过期，重试时重新解析（下到一半的接着下，见 run_channels）
                    if j.meta.as_ref().and_then(|m| m.extractor.as_deref()) == Some(CHANNELS) {
                        j.meta = None;
                    }
                    j.err = None;
                    j.fail = None;
                    j.retry_at = None;
                    j.boost = true;
                    for (k, s) in j.segs.iter_mut().enumerate() {
                        if *s == SegState::Failed {
                            *s = SegState::Wait;
                            j.tries[k] = 0;
                        }
                    }
                    if j.phase != Phase::Pick {
                        j.phase = if j.meta.is_some() { Phase::Dl } else { Phase::Probe };
                    }
                    j.log(tr!("重试§任务记录"));
                });
            }
            // 只对失败了的：还在下的时候把没下成的那几段改回「等着」，没有人会去下它们，最后当成都下好了去合并
            JobAction::Segretry if st == JobState::Failed => {
                self.shift(id, Ask::Retry, |j| {
                    for (k, s) in j.segs.iter_mut().enumerate() {
                        if *s == SegState::Failed {
                            *s = SegState::Wait;
                            j.tries[k] = 0;
                        }
                    }
                    j.err = None;
                    j.fail = None;
                    j.retry_at = None;
                    j.boost = true;
                    j.phase = Phase::Dl;
                    j.log(tr!("再试一次§任务记录"));
                });
            }
            JobAction::Pickgo => {
                if let Some(r) = self.running.lock().unwrap().get(&id) {
                    r.pick.notify_one();
                }
            }
            JobAction::Stop => {
                self.stop_recording(id, None)?;
                // 人点的停止：自动录直播间的，这一场不再接着录（live.rs）
                self.handle(id).update(|j| {
                    if let Some(r) = j.rec.as_mut() {
                        r.by_user = true;
                    }
                });
            }
            _ => {}
        }
        self.persist_queue();
        self.wake.notify_one();
        Ok(())
    }

    /// 录直播「停止并保存」：界面马上换成「正在保存录到的部分」（不等引擎反应过来），引擎收到以后让录制的进程收尾，
    /// 录到的部分照常整理、入库。`limit`：录满了设定的秒数、自动停下的（AI 助手、命令行 `--max-minutes`），任务记录里写明
    fn stop_recording(&self, id: JobId, limit: Option<u64>) -> Result<()> {
        let j = self.job(id).ok_or_else(|| anyhow!(tr!("没有这个任务")))?;
        // 已经在保存了（点了两次，或者刚好录满时又点了停止）
        if j.rec.as_ref().is_some_and(|r| r.stopping) {
            return Ok(());
        }
        if !j.recording() {
            // 插件按代码认出「刚好直播自己结束了」，不当成失败（content.js、Popup.tsx）
            return Err(crate::errors::coded("NOT_RECORDING", tr!("只有正在录制的直播才能「停止并保存」")));
        }
        self.handle(id).update(|j| {
            j.phase = Phase::Merge;
            j.merge = 0.0;
            j.speed = 0.0;
            if let Some(r) = j.rec.as_mut() {
                r.stopping = true;
                r.until.get_or_insert(now_ms());
                r.full = limit.is_some();
            }
            match limit {
                Some(s) => j.log(tr!("录满设定的 {limit}，自动停止，正在保存录到的部分", limit = limit_label(s))),
                None => j.log(tr!("停止录制，正在保存录到的部分")),
            }
        });
        if let Some(r) = self.running.lock().unwrap().get(&id) {
            r.finish.cancel();
        }
        Ok(())
    }

    /// 自动录的直播间下播了、或者直播流卡住不动了（live.rs）：停止并保存。和人点的不一样，还在播的话下次照样接着录
    pub fn stop_stalled(&self, id: JobId) {
        if self.stop_recording(id, None).is_ok() {
            self.persist_queue();
            self.wake.notify_one();
        }
    }

    pub fn set_variant(&self, id: JobId, idx: usize) -> Result<()> {
        self.handle(id).update(|j| {
            if idx < j.vars.len() && j.phase == Phase::Pick {
                j.v_idx = idx;
                j.size = j.vars[idx].mb;
            }
        });
        Ok(())
    }

    /// 桌面端启动时调一次：能弹窗口问用户存到哪（收 `Event::AskDir`）。没人收的话（命令行、服务器、手机）任务会一直停着等，所以默认不问
    pub fn set_asks_dir(&self, on: bool) {
        self.asks_dir.store(on, Ordering::SeqCst);
    }

    /// 问存到哪的窗口从哪个文件夹打开：上次选的，没有（或者不在了）就是平时存这一类东西的地方
    pub fn ask_dir_start(&self, id: JobId) -> PathBuf {
        let s = self.settings();
        let audio = self.job(id).is_some_and(|j| j.req.audio_only);
        let usual = self.paths.dir_for_kind(if audio { "audio" } else { "video" }).to_path_buf();
        [PathBuf::from(s.ask_dir_last), PathBuf::from(s.save_dir)].into_iter().find(|p| p.is_absolute() && p.is_dir()).unwrap_or(usual)
    }

    /// 给这几个任务单独选了保存的文件夹：还在等着选的开始下，失败了的（「换保存位置」）换过去重试。别的状态的不动
    pub fn set_job_dir(&self, ids: &[JobId], dir: &Path) -> Result<()> {
        if !dir.is_absolute() || !dir.is_dir() {
            bail!(tr!("没有这个文件夹：{path}", path = dir.display()));
        }
        for &id in ids {
            let Some((asking, st)) = self.job(id).map(|j| (j.ask_dir, j.state)) else { continue };
            if !asking && st != JobState::Failed {
                continue;
            }
            self.handle(id).update(|j| {
                j.req.output_dir = Some(dir.to_path_buf());
                j.out_dir = Some(dir.to_path_buf());
                j.log(tr!("保存位置：{dir}", dir = dir.display()));
                if asking {
                    j.ask_dir = false;
                    j.state = JobState::Queue;
                }
            });
            if !asking {
                self.act(id, JobAction::Retry)?;
            }
        }
        self.persist_queue();
        self.wake.notify_one();
        Ok(())
    }

    pub fn pause_all(&self) {
        let ids: Vec<JobId> = self.jobs().into_iter().filter(|j| matches!(j.state, JobState::Run | JobState::Queue)).map(|j| j.id).collect();
        for id in ids {
            let _ = self.act(id, JobAction::Pause);
        }
    }
    pub fn resume_all(&self) {
        let ids: Vec<JobId> = self.jobs().into_iter().filter(|j| j.state == JobState::Pause).map(|j| j.id).collect();
        for id in ids {
            let _ = self.act(id, JobAction::Resume);
        }
    }

    /// 停下一个正在下载 / 排队的任务，记成「暂停」（和用户点暂停一样：下到一半的文件留着，继续时接着下）
    fn pause_now(&self, id: JobId, log: String) {
        self.shift(id, Ask::Pause, |j| {
            j.speed = 0.0;
            j.boost = false;
            for s in j.segs.iter_mut() {
                if matches!(s, SegState::Loading | SegState::Retrying) {
                    *s = SegState::Wait;
                }
            }
            if j.phase == Phase::Pick {
                j.pick_until = None;
            }
            j.log(log);
        });
    }

    /// 点「重新打开」装 Captae 的更新之前（桌面端 app_update.rs）：正在下载、排队的任务停下来记成「暂停」、做上记号，马上写进 queue.json；
    /// 新版打开后桌面端调 `release_held(true)` 把它们接着下。录直播的不停（重新打开后整理录到的部分），等选播放列表条目的不动。
    /// 不先停下来的话，退出前结束 aria2c、yt-dlp 会被当成下载出错：Windows 上更新插件先收拾（结束附带程序）再去运行安装程序，
    /// 中间这段时间里任务被记成「失败」写进 queue.json，新版打开后就不会接着下（Devin 的 Windows U4）。返回停下来的任务数
    pub fn hold_for_update(&self) -> usize {
        self.hold_running(tr!("重新打开 Captae 装更新：先停下，新版打开后接着下"))
    }

    /// [`Core::hold_for_update`] 的那一套，任务记录里那句话由调用方给：服务器收到停止信号时用的也是它，那里说的不是「装更新」
    pub fn hold_running(&self, log: String) -> usize {
        let ids: Vec<JobId> = self
            .jobs()
            .into_iter()
            .filter(|j| matches!(j.state, JobState::Run | JobState::Queue) && j.rec.is_none() && !j.choose)
            .map(|j| j.id)
            .collect();
        for &id in &ids {
            self.pause_now(id, log.clone());
        }
        self.held.lock().unwrap().extend(ids.iter().copied());
        self.persist_queue();
        ids.len()
    }

    /// 去掉 `hold_for_update` 做的记号。`resume`：其中还暂停着的接着下（新版打开后确认真的更新过了；或者没装成、留在这个进程里继续）。
    /// 不接着下的（版本没变的重新打开）照平时一样暂停着，补上恢复队列时为它省掉的那句「点继续接着下」。返回接着下的任务
    pub fn release_held(&self, resume: bool) -> Vec<JobId> {
        let ids: Vec<JobId> = self.held.lock().unwrap().drain().collect();
        let mut out = vec![];
        for id in ids {
            let paused = self.job(id).is_some_and(|j| j.state == JobState::Pause && !j.choose);
            if resume && paused && self.act(id, JobAction::Resume).is_ok() {
                out.push(id);
            } else if paused && self.restored.lock().unwrap().contains(&id) {
                self.handle(id).update(|j| j.log(tr!("Captae 重新打开，任务已恢复，点继续接着下")));
            }
        }
        self.restored.lock().unwrap().clear();
        self.persist_queue();
        out
    }

    /// 按规则（flow.rs）改一个任务的状态，真的改了才做 `f`，返回改了没有。停下来的（暂停、让出位置）把正在跑的也结束掉。
    /// 状态和「正在跑」的登记一起改，中间别人插不进来；锁的顺序都是先 `running` 再 `jobs`。
    /// 原来是先停下、再改状态，调度器正好在中间看到的话会再开始一次：界面上写着已暂停，其实还在下
    fn shift(&self, id: JobId, ask: Ask, f: impl FnOnce(&mut Job)) -> bool {
        let mut running = self.running.lock().unwrap();
        if !self.job(id).is_some_and(|j| flow::after(j.look(), ask).is_some()) {
            return false;
        }
        let moved = self.handle(id).update(|j| match flow::after(j.look(), ask) {
            Some(s) => {
                j.state = s;
                f(j);
                true
            }
            None => false,
        });
        if moved == Some(true) && flow::stops(ask) {
            if let Some(r) = running.remove(&id) {
                r.cancel.cancel();
            }
        }
        moved == Some(true)
    }

    /// 停下一个任务、从列表里拿掉
    fn drop_job(&self, id: JobId) -> Option<Job> {
        let mut running = self.running.lock().unwrap();
        let j = self.take_out(&mut self.jobs.lock().unwrap(), id);
        if let Some(r) = running.remove(&id) {
            r.cancel.cancel();
        }
        j
    }

    #[cfg(test)]
    fn stop(&self, id: JobId) {
        if let Some(r) = self.running.lock().unwrap().remove(&id) {
            r.cancel.cancel();
        }
    }

    /// 从列表里拿掉一个任务，留一份给还没停下来的那部分看（`JobHandle::snapshot`）
    fn take_out(&self, jobs: &mut BTreeMap<JobId, Job>, id: JobId) -> Option<Job> {
        let mut gone = self.gone.lock().unwrap();
        gone.insert(id, jobs.get(&id)?.clone());
        while gone.len() > 64 {
            gone.pop_first();
        }
        jobs.remove(&id)
    }

    /// 这个任务会用到的 M3U8 播放列表。中间目录是按列表的地址算的，列表里别的任务（没下完的）也指到同一个的不算：那个目录现在归它。
    /// 不能只比任务的链接，主列表和它里面某一档的地址分别加进来，用的是同一个目录
    /// 别的任务只算它选中的那一档，同一个主列表里没选的它不会用
    fn own_playlists(&self, j: &Job) -> Vec<String> {
        let used: HashSet<String> = self
            .jobs()
            .iter()
            .filter(|o| o.id != j.id && o.state != JobState::Done)
            .flat_map(|o| o.vars.get(o.v_idx).map(|v| v.uri.clone()).into_iter().chain(std::iter::once(o.url.clone())))
            .collect();
        j.vars.iter().map(|v| v.uri.clone()).chain(std::iter::once(j.url.clone())).filter(|u| !used.contains(u)).collect()
    }

    /// 取消、移除的任务真的停下来以后再清一次 M3U8 的中间目录：取消那一刻正在写的一段会把刚删掉的目录又建出来。
    /// 返回清干净了没有（Windows 上那一段还开着时删不掉）
    fn sweep_cancelled(&self, id: JobId) -> bool {
        if self.job(id).is_some() {
            return true; // 暂停：留着，下次接着下
        }
        let Some(j) = self.gone.lock().unwrap().get(&id).cloned() else { return true };
        self.own_playlists(&j).iter().map(|v| hls::work_dir(&self.paths, v)).fold(true, |ok, d| {
            let _ = std::fs::remove_dir_all(&d);
            ok && !d.exists()
        })
    }

    /// yt-dlp 的任务的中间目录。Captae 重新打开以后恢复的任务不知道自己的（tmp 不存盘）：按会用到的几个保存位置算出来
    fn temp_dirs(&self, j: &Job) -> Vec<PathBuf> {
        if let Some(t) = &j.tmp {
            return vec![t.clone()];
        }
        if j.eng != Engine::YtDlp {
            return vec![];
        }
        let s = self.settings();
        let dirs = [j.req.output_dir.clone(), Some(PathBuf::from(&s.save_dir)).filter(|p| !p.as_os_str().is_empty()), Some(self.paths.movies.clone()), Some(self.paths.music.clone()), Some(self.paths.pictures.clone())];
        dirs.into_iter().flatten().map(|d| ytdlp::temp_dir(&d, &j.url, j.req.playlist_item, j.req.stream.as_deref())).collect()
    }

    fn cleanup_partial(&self, j: &Job) {
        for v in &self.own_playlists(j) {
            let _ = std::fs::remove_dir_all(hls::work_dir(&self.paths, v));
            // 0.5.0 及以前按另一种名字放的
            let _ = std::fs::remove_dir_all(hls::legacy_work_dir(&self.paths, v));
        }
        // 取消录直播：录到的都不要了（M3U8 引擎的中间目录；yt-dlp 的在 remove_tmp 里删，电台流就是下面的 j.path）
        if let Some(raw) = j.rec.as_ref().and_then(|r| r.raw.as_ref()) {
            if raw.is_dir() && raw.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("hls-rec-")) {
                let _ = std::fs::remove_dir_all(raw);
            }
        }
        // 中间目录、读到的信息都按链接算：列表里还有同一个链接没下完的（比如另一档清晰度），那是它的，留着
        let rest: Vec<Job> = self.jobs().into_iter().filter(|o| o.id != j.id && o.state != JobState::Done && o.url == j.url && o.req.playlist_item == j.req.playlist_item).collect();
        let used: HashSet<PathBuf> = rest.iter().flat_map(|o| self.temp_dirs(o)).collect();
        for t in self.temp_dirs(j).into_iter().filter(|t| !used.contains(t) && (j.tmp.is_some() || t.is_dir())) {
            remove_tmp(&t);
        }
        if rest.is_empty() {
            let _ = std::fs::remove_file(info_json_path(&self.paths, &j.url, j.req.playlist_item));
        }
        // 已经进了素材库的（下完了、正在执行预设里下载之后的步骤时被取消）：文件是用户的素材，不删，只停掉后面的步骤
        if j.state != JobState::Done && j.asset_id.is_none() {
            if let Some(p) = &j.path {
                if j.gallery.is_some() && p.is_dir() {
                    // 图集：文件夹是这个任务建的。已经进了素材库的（上次下好的）留着
                    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                        let f = e.path();
                        if f.is_file() && !matches!(self.lib.by_path(&f), Ok(Some(_))) {
                            let _ = std::fs::remove_file(&f);
                        }
                    }
                    let _ = std::fs::remove_dir(p);
                } else {
                    let _ = std::fs::remove_file(p);
                    let _ = std::fs::remove_file(format!("{}.aria2", p.display()));
                }
                // 合集的文件夹：里面什么都没有了才删得掉
                if let (Some(_), Some(d)) = (&j.req.folder, p.parent()) {
                    let _ = std::fs::remove_dir(d);
                }
            }
        }
    }

    // ------------------------------------------------------------------ 调度

    async fn scheduler(self) {
        loop {
            self.schedule_once();
            tokio::select! {
                _ = self.wake.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_millis(1000)) => {}
            }
        }
    }

    fn schedule_once(&self) {
        // 网站要求放慢（rate_limited）的任务：到点自动重试
        let now = now_ms();
        let due: Vec<JobId> = self.jobs().into_iter().filter(|j| j.state == JobState::Failed && j.retry_at.is_some_and(|t| t <= now)).map(|j| j.id).collect();
        for id in due {
            self.shift(id, Ask::AutoRetry, |j| {
                j.retry_at = None;
                j.auto_retries += 1;
                j.err = None;
                j.fail = None;
                if j.phase != Phase::Pick {
                    j.phase = if j.meta.is_some() { Phase::Dl } else { Phase::Probe };
                }
                j.log(tr!("自动重试（第 {n} 次）", n = j.auto_retries));
            });
        }
        let conc = self.settings.read().unwrap().concurrency.max(1) as usize;
        let mut order: Vec<Job> = self.jobs().into_iter().filter(|j| matches!(j.state, JobState::Run | JobState::Queue)).collect();
        order.sort_by_key(|j| j.pri);
        // 录直播设了最多录多久（AI 助手默认 10 分钟、命令行 --max-minutes）：录满了自动「停止并保存」。
        // 调度器至少每秒转一次，误差在一秒以内
        let full: Vec<(JobId, u64)> = order
            .iter()
            .filter_map(|j| {
                let max = j.rec.as_ref()?.max?;
                (j.recording() && now - j.rec.as_ref()?.since >= max as i64 * 1000).then_some((j.id, max))
            })
            .collect();
        for (id, max) in full {
            if self.stop_recording(id, Some(max)).is_ok() {
                self.persist_queue();
            }
        }
        let mut slots = conc;
        for j in order {
            let running = self.running.lock().unwrap().contains_key(&j.id);
            // 录着的直播不让位：停下来再接着录，中间会缺一段
            match flow::turn(&mut slots, running, j.boost || j.rec.is_some(), !running && self.twin_running(&j)) {
                Turn::Start => self.start(j.id),
                Turn::Leave => {}
                // 并发数调小了：让出位置，回到排队
                Turn::Yield => {
                    self.shift(j.id, Ask::Yield, |j| {
                        j.speed = 0.0;
                        for s in j.segs.iter_mut() {
                            if matches!(s, SegState::Loading | SegState::Retrying) {
                                *s = SegState::Wait;
                            }
                        }
                    });
                }
            }
        }
    }

    /// 同一个链接的另一个任务正在用 yt-dlp 下（比如两档清晰度都点了）：中间目录、信息文件都按链接算，一起下会互相拿走对方的成品，
    /// 报「没有这个文件」（2026-12-24 实测）。这个先排着，那个下完再开始。在录直播的、停在等人选的不算，不让这个一直等
    fn twin_running(&self, j: &Job) -> bool {
        if j.eng != Engine::YtDlp || j.rec.is_some() {
            return false;
        }
        let ids: Vec<JobId> = self.running.lock().unwrap().keys().copied().filter(|id| *id != j.id).collect();
        ids.into_iter().filter_map(|id| self.job(id)).any(|o| o.eng == Engine::YtDlp && o.url == j.url && o.req.playlist_item == j.req.playlist_item && !o.live && o.rec.is_none() && o.phase != Phase::Pick)
    }

    fn start(&self, id: JobId) {
        let cancel = CancellationToken::new();
        let pick = Arc::new(Notify::new());
        {
            // 排的时候还能开始，轮到时可能已经暂停、取消了：登记之前再看一次（登记和改状态一起，见 `shift`）
            let mut running = self.running.lock().unwrap();
            let go = !running.contains_key(&id)
                && self.handle(id).update(|j| {
                    let Some(s) = flow::after(j.look(), Ask::Start) else { return false };
                    j.state = s;
                    j.err = None;
                    j.fail = None;
                    j.retry_at = None;
                    j.log(tr!("开始§任务记录"));
                    true
                }) == Some(true);
            if !go {
                return;
            }
            running.insert(id, Running { cancel: cancel.clone(), pick: pick.clone(), finish: CancellationToken::new() });
        }
        let core = self.clone();
        tokio::spawn(async move {
            let r = tokio::select! {
                r = core.pipeline(id, pick) => Some(r),
                _ = cancel.cancelled() => None,
            };
            // Captae 正在退出（`tools::kill_all` 已经开始结束附带程序）：aria2c、yt-dlp、ffmpeg 是被结束的，不是下载出错，
            // 不记成失败、不写 queue.json，留着开始下载时存的「下载中」，下次打开恢复成暂停（录直播的照旧整理录到的部分）。
            // Windows 上装更新时尤其要紧：更新插件先收拾再运行安装程序，这段时间里任务会被记成失败（Devin 的 Windows U4）
            if r.as_ref().is_some_and(|r| r.is_err()) && crate::tools::quitting() {
                return;
            }
            // 被停下来的（`settle` 认得出来）不记结果。下完那一刻正好被停下来的，文件已经好了，照样算下完
            let ended = r.is_some_and(|r| core.settle(id, &cancel, r)) || core.job(id).is_some_and(|j| j.state == JobState::Done);
            if !ended {
                // 写文件在另外的线程上，停下来那一刻可能还有一段没写完
                for ms in [300, 1000, 3000] {
                    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                    if core.sweep_cancelled(id) {
                        break;
                    }
                }
                return;
            }
            // 订阅加进来的：订阅页那一条跟着改成下完了 / 没下成（按条目编号认，任务编号每次打开都重新排）
            if let Some((item, j)) = core.job(id).and_then(|j| j.req.sub_item.map(|i| (i, j))) {
                if j.req.record_live && matches!(j.state, JobState::Done | JobState::Failed) {
                    crate::live::on_job_end(&core, item, &j);
                }
                match j.state {
                    JobState::Done => crate::subs::on_job_end(&core, item, j.asset_id, true),
                    JobState::Failed => crate::subs::on_job_end(&core, item, None, false),
                    _ => {}
                }
            }
            core.finish_waiters(id);
            core.persist_queue();
            core.wake.notify_one();
        });
    }

    /// 一次下载跑完了：失败的记成失败，然后把「正在跑」的登记去掉。
    /// 返回 false：跑完之前（或者就在这一刻）被暂停、取消、让位了，那次停下来说了算，结果不要。
    /// 原来是先去掉登记、再记失败：中间点了暂停的会变成失败，调度器也可能在中间又开始一次
    fn settle(&self, id: JobId, cancel: &CancellationToken, r: Result<()>) -> bool {
        if cancel.is_cancelled() {
            return false;
        }
        let failed = r.err().map(|e| crate::errors::from_anyhow(&e, &self.job(id).map(|j| j.url).unwrap_or_default()));
        // 重试也接不上的失败（不是媒体、已删除、DRM、直播……）：.captae-tmp 里这个任务的中间文件删掉（FIXES 第 6 项）
        use crate::errors::ErrorCode::*;
        if failed.as_ref().is_some_and(|f| matches!(f.code, NoMedia | Unavailable | Drm | Unsupported | Live | LiveUpcoming | NeedLogin)) {
            if let Some(j) = self.job(id) {
                if let Some(t) = &j.tmp {
                    remove_tmp(t);
                }
                // 直链（aria2）下到一半的文件直接写在保存位置：留着会被当成下好的文件（Dropbox 链接失效 410 时留下了半个 .MP4）
                // 只删旁边有 .aria2 控制文件的（没下完、是这个任务自己的），同名的旧文件不碰
                if j.eng == Engine::Aria2 || j.meta.as_ref().and_then(|m| m.extractor.as_deref()) == Some(CHANNELS) {
                    if let Some(p) = &j.path {
                        let ctl = PathBuf::from(format!("{}.aria2", p.display()));
                        if ctl.exists() {
                            let _ = std::fs::remove_file(p);
                            let _ = std::fs::remove_file(&ctl);
                        }
                    }
                }
            }
        }
        // 登记还是这一次的（停下来都是拿着这把锁、连登记一起去掉的），才轮到它记结果
        let mut running = self.running.lock().unwrap();
        if cancel.is_cancelled() {
            return false;
        }
        if let Some(f) = failed {
            self.handle(id).update(|j| fail_job(j, f));
        }
        running.remove(&id);
        true
    }

    fn finish_waiters(&self, id: JobId) {
        if let Some(j) = self.job(id) {
            if let Some(ws) = self.done.lock().unwrap().remove(&id) {
                for w in ws {
                    let _ = w.send(j.clone());
                }
            }
        }
    }

    fn ctx(&self, id: JobId) -> Ctx {
        let finish = self.running.lock().unwrap().get(&id).map(|r| r.finish.clone()).unwrap_or_default();
        // 网页给的地址（浏览器插件交来的任务）不管什么模式都查内网；别的按模式和设置
        let guard = self.block_internal() || self.job(id).is_some_and(|j| j.req.from_web());
        let tools = self.toolbox_for(guard);
        let mut settings = self.settings();
        // yt-dlp 的「用 aria2 加速」不开的两种情况：socks 代理（aria2c 不认 socks，yt-dlp 把代理交给它它就报错）；
        // 对所有任务都拦内网地址的 Core（服务器模式：aria2c 自己跟着跳转走，拦不住，和直链不交给它是一个道理）
        if tools.proxy().socks() || self.block_internal() {
            settings.ytdlp_use_aria2 = false;
        }
        Ctx { tools, http: self.http_for(guard), paths: self.paths.clone(), settings, h: self.handle(id), auth: login::Auth::default(), finish }
    }

    /// 播放列表 / 多视频帖子选好了条目：每个条目单独成一个下载任务，原来那个等选择的任务去掉。
    /// `ids` 是条目的 id（`entries[].id`）；传 `["all"]` 表示全部。返回新建的任务。
    pub fn choose(&self, id: JobId, ids: &[String]) -> Result<Vec<Job>> {
        let parent = self.job(id).ok_or_else(|| anyhow!(tr!("没有这个任务")))?;
        if !parent.choose || parent.entries.is_empty() {
            return Err(anyhow!(tr!("这个任务不是等选条目的播放列表")));
        }
        let all = ids.iter().any(|x| x == "all");
        let picked: Vec<&Entry> = parent.entries.iter().filter(|e| all || ids.iter().any(|x| x == &e.id || x == &e.n.to_string())).collect();
        if picked.is_empty() {
            return Err(anyhow!(tr!("没有选中任何条目")));
        }
        let folder = folder_of(&parent, &picked);
        let mut out = vec![];
        for e in picked {
            let mut req = parent.req.clone();
            req.folder = folder.clone();
            match e.item {
                Some(n) => {
                    req.url = parent.url.clone();
                    req.playlist_item = Some(n);
                }
                None => {
                    req.url = e.url.clone();
                    req.playlist_item = None;
                    // 合集里的一条自己又分 P：选的时候就是要它，不再一条一条停下来问（AI 助手、命令行在等这个任务的结果，照旧交回去让它选）
                    req.all_parts = ytdlp::bilibili_parts(&e.url) && !req.origin.as_deref().is_some_and(|o| o.starts_with("agent:"));
                }
            }
            req.page_title = Some(e.title.clone()).filter(|t| !t.is_empty());
            out.push(self.add(req)?);
        }
        self.drop_job(id);
        self.done.lock().unwrap().remove(&id);
        self.emit(Event::JobRemoved { id });
        self.persist_queue();
        self.wake.notify_one();
        Ok(out)
    }

    /// 一个任务从读取信息到入库的完整流程。
    async fn pipeline(&self, id: JobId, pick: Arc<Notify>) -> Result<()> {
        let h = self.handle(id);
        let mut ctx = self.ctx(id);
        // Captae 上次在录直播时退出了：不重新录，把录到的部分整理好
        if h.snapshot().rec.as_ref().is_some_and(|r| r.interrupted) {
            return self.recover_recording(&h, &ctx).await;
        }
        // 对象存储：上次已经下完、入了库，停在往对象存储传的那一步（那时被暂停，或者服务器重启了）：
        // 文件就是那条素材，把没传完的接着传就行。不这样的话直链、M3U8 会整个重新下一遍，素材库里多出一条「x (2).mp4」
        if self.storage.is_remote() {
            let snap = h.snapshot();
            if let (true, Some(aid), Some(p)) = (snap.storing, snap.asset_id, snap.path.clone()) {
                if self.lib.get(aid).ok().flatten().is_some_and(|a| a.path == p) && (p.is_file() || self.stored(&p).is_some()) {
                    self.stash_for_job(&h, aid).await;
                    self.finish_done(&h, &p, aid, None);
                    return Ok(());
                }
            }
        }
        // lnkd.in 这种要联网才拆得开的跳转：换成目标链接再往下走（FIXES 第 11 项）
        if let Some(t) = detect::unwrap_remote(&ctx.http, &h.snapshot().url).await {
            if let Some(d2) = detect::detect(&t) {
                h.update(|j| {
                    j.log(tr!("这是跳转链接，目标是 {target}", target = t));
                    j.url = t.clone();
                    j.req.url = t.clone();
                    j.src = detect::short_src(&t);
                    j.plat = d2.plat.map(str::to_string);
                    j.eng = d2.eng;
                });
            }
        }
        let job = h.snapshot();
        // 内网地址：交给下载引擎（外部程序）之前先查一次。Captae 自己的请求由 ctx.http 在连接时查，跳转以后的也查得到
        crate::net::guard_url(&ctx.tools, &job.url).await?;
        // 登录状态：这次带不带、带哪一份（见 login.rs）。YouTube 只有这个任务报过要登录 / 要验证以后才带
        ctx.auth = self.auth_for(&job, job.needs_login).await;
        self.note_auth(&h, &ctx.auth, &job);
        let req = job.req.clone();
        let preset = req.preset.as_deref().and_then(|n| self.preset(n));
        let no_watermark = preset.as_ref().map(|p| p.steps.iter().any(|s| matches!(Step::parse(s), Step::NoWatermark))).unwrap_or(false);
        let d = detect::detect(&job.url).ok_or_else(|| anyhow!(tr!("链接无效")))?;
        let mut eng = job.eng;
        let mut kind_hint = if req.audio_only { "audio" } else { "video" };

        // ---- 1. 读取信息 ----
        let info_json = info_json_path(&self.paths, &job.url, req.playlist_item);
        let mut aria_name: Option<String> = job.path.as_ref().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string());
        let mut hls_pick: Option<(String, Option<String>)> = None;
        if job.meta.is_none() || (eng == Engine::Hls && job.phase == Phase::Pick) || (eng == Engine::Hls && job.vars.is_empty() && job.segs.is_empty()) {
            h.update(|j| {
                j.phase = Phase::Probe;
                j.log(tr!("正在读取视频信息"));
                j.probe_at = Some(crate::util::now_ms());
            });
            // 直链先 HEAD：打开是网页（Dropbox 分享页、Commons 文件页）改走下载引擎（FIXES 第 9 项）；电台流按直播（第 13 项）
            let mut pre_head: Option<aria2::Head> = None;
            if eng == Engine::Aria2 {
                let head = aria2::head(&ctx.http, &job.url, &req.headers, &ctx.auth.jar()).await?;
                if head.is_html() {
                    eng = Engine::YtDlp;
                    h.update(|j| {
                        j.eng = Engine::YtDlp;
                        j.log(tr!("这个地址打开是网页，不是文件，改成按网页读取"));
                    });
                } else {
                    let m3u8 = head.content_type.as_deref().is_some_and(|c| c.contains("mpegurl"));
                    if !m3u8 && head.is_stream() && !req.record_live {
                        return Err(crate::errors::radio(format!("audio stream without length (icy={}): {}", head.icy, job.url)).into());
                    }
                    pre_head = Some(head);
                }
            }
            match eng {
                Engine::YtDlp => {
                    let nh = h.clone();
                    let note = move |s: String| {
                        nh.update(|j| j.warn(s));
                    };
                    let pr = ytdlp::ProbeReq { url: &job.url, headers: &req.headers, item: req.playlist_item, record_live: req.record_live, note: &note, auth: Some(&ctx.auth).filter(|a| !a.is_empty()), extra: vec![] };
                    let mut res = ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await;
                    // YouTube 要登录 / 要验证（年龄限制、会员、确认不是机器人）：有现成的登录状态就当场带上再读一次，不用用户再点
                    if let Err(f) = &res {
                        if matches!(f.code, crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::NeedVerify) && ctx.auth.is_empty() && !job.needs_login {
                            h.update(|j| j.needs_login = true);
                            let a = self.auth_for(&h.snapshot(), true).await;
                            if !a.is_empty() {
                                let msg = f.message.clone();
                                h.update(|j| j.warn(tr!("{reason}，带上登录状态再读一次", reason = msg)));
                                self.note_auth(&h, &a, &job);
                                ctx.auth = a;
                                let pr = ytdlp::ProbeReq { url: &job.url, headers: &req.headers, item: req.playlist_item, record_live: req.record_live, note: &note, auth: Some(&ctx.auth), extra: vec![] };
                                res = ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await;
                            }
                        }
                    }
                    // 读浏览器里的登录状态失败了（Windows 上 Chrome 的 app-bound 加密、浏览器开着锁住了数据库，Linux 上密钥环没解锁……）：
                    // yt-dlp 会让整个读取失败。说清楚原因，这次不带浏览器的登录状态再读一次（公开的视频照样能下）
                    if let (Err(f), Some(b)) = (&res, ctx.auth.browser.clone()) {
                        if let Some(hint) = login::browser_failure_hint(&format!("{}\n{}", f.raw, f.message), &b) {
                            h.update(|j| j.warn(tr!("{reason}。这次先不带它的登录状态再读一次", reason = hint)));
                            ctx.auth = login::Auth::default();
                            let pr = ytdlp::ProbeReq { url: &job.url, headers: &req.headers, item: req.playlist_item, record_live: req.record_live, note: &note, auth: None, extra: vec![] };
                            res = ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await;
                        }
                    }
                    // 没读出来、但知道标题和封面的（抖音在这台机器上取不到详情时，sites/douyin/detail.rs）：先写到任务上
                    if let Some(k) = res.as_ref().err().and_then(|f| f.known.as_ref()) {
                        h.update(|j| {
                            if let Some(t) = k.title.as_ref().filter(|t| !t.trim().is_empty()) {
                                j.title = t.clone();
                                j.untitled = false;
                            }
                            j.thumb = j.thumb.take().or_else(|| k.thumbnail.clone());
                        });
                    }
                    match res? {
                        ytdlp::Probed::Channels(v) => {
                            // 视频号：存下来，下载那一步走直链、下完解密（run_channels）。重试时是重新解析的：先和上次的比
                            channels_keep_or_drop(&h, &info_json, &v).await;
                            let _ = tokio::fs::write(&info_json, serde_json::to_vec(&v).unwrap_or_default()).await;
                            h.update(|j| {
                                j.title = v.title.clone();
                                j.untitled = false;
                                j.thumb = v.cover.clone();
                                j.dur = v.duration.map(clock).unwrap_or_default();
                                j.fmt = match v.height.zip(v.width) {
                                    Some((hh, ww)) => format!("MP4 · {}p", hh.min(ww)),
                                    None => "MP4".into(),
                                };
                                j.meta = Some(crate::engine::MediaInfo {
                                    title: Some(v.title.clone()),
                                    uploader: v.author.clone(),
                                    thumbnail: v.cover.clone(),
                                    webpage_url: Some(j.url.clone()),
                                    extractor: Some(CHANNELS.into()),
                                    width: v.width,
                                    height: v.height,
                                    duration: v.duration,
                                    ..Default::default()
                                });
                                // 新的接口回的地址没加密（channels.rs 开头），不说「下完解开」
                                j.log(match (&v.spec, v.decode_key.is_some()) {
                                    (Some(spec), true) => tr!("用你登录的腾讯元宝解析到了预览档（{spec}），下完在这台电脑上解开", spec = spec),
                                    (None, true) => tr!("用你登录的腾讯元宝解析到了视频，下完在这台电脑上解开"),
                                    (Some(spec), false) => tr!("用你登录的腾讯元宝解析到了视频（{spec}）", spec = spec),
                                    (None, false) => tr!("用你登录的腾讯元宝解析到了视频"),
                                });
                            });
                        }
                        ytdlp::Probed::Gallery(g) => {
                            // 图集（小红书图文、抖音图集）：存下来，下载那一步一张一张下（run_gallery）
                            let _ = tokio::fs::write(&info_json, serde_json::to_vec(&g).unwrap_or_default()).await;
                            let (n, live) = (g.items.len(), g.live_count());
                            let site = crate::i18n::dynamic(&g.site);
                            h.update(|j| {
                                j.title = if g.title.trim().is_empty() { tr!("{site} 的 {n} 张图", site = site, n = n) } else { g.title.clone() };
                                j.untitled = false;
                                j.thumb = g.items.first().map(|i| i.alt.clone().unwrap_or_else(|| i.url.clone()));
                                j.fmt = tr!("图集 · {n} 张", n = n);
                                j.gallery = Some(crate::model::GalleryState { n, done: 0, live, failed: 0 });
                                j.meta = Some(crate::engine::MediaInfo { title: Some(g.title.clone()), uploader: g.author.clone(), webpage_url: Some(g.page.clone()), extractor: Some(g.site.clone()), ..Default::default() });
                                j.log(if live > 0 { tr!("这是图集，一共 {n} 张，其中 {live} 张是实况", n = n, live = live) } else { tr!("这是图集，一共 {n} 张", n = n) });
                            });
                        }
                        ytdlp::Probed::List { title, entries, .. } => {
                            // 播放列表、多视频帖子：停下来等用户选（state=pause + phase=probe + choose）
                            let n = entries.len();
                            h.update(|j| {
                                j.state = JobState::Pause;
                                j.phase = Phase::Probe;
                                j.boost = false;
                                j.speed = 0.0;
                                j.choose = true;
                                // 频道、播放列表、播客能顺便订阅（选条目那里的「订阅这个频道」）；多视频帖子不能
                                j.list_kind = Some(crate::subs::list_kind(&j.url).to_string());
                                j.thumb = entries.iter().find_map(|e| e.thumb.clone());
                                j.entries = entries;
                                j.title = title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tr!("{host} 的 {n} 个视频", host = d.host, n = n));
                                j.untitled = false;
                                j.log(tr!("这里有 {n} 个视频，选好要下载的再开始", n = n));
                            });
                            if req.all_parts {
                                // 选条目会把这个任务自己拿掉，不能在它自己的流程里做
                                let c = self.clone();
                                tokio::spawn(async move {
                                    if let Err(e) = c.choose(id, &["all".to_string()]) {
                                        tracing::warn!("任务 {id}：分 P 没有自动展开：{e:#}");
                                    }
                                });
                            }
                            return Ok(());
                        }
                        ytdlp::Probed::Video { info, mut raw, playlist, extra } => {
                            // 下载时用 --load-info-json，不再重新解析网页。存盘前去掉我们带进去的登录 cookie（下载时会重新带上）
                            ytdlp::strip_auth_cookies(&mut raw, &ctx.auth);
                            ytdlp::prepare_info(&mut raw);
                            // 单张图片（picsum、Truth Social 引用帖）：照原样存成图片（FIXES 第 8 项）
                            let image = ytdlp::Shape::of(Some(&info)).image;
                            if let Ok(b) = serde_json::to_vec(&raw) {
                                let _ = tokio::fs::write(&info_json, b).await;
                            }
                            let title = ytdlp::title_or(&info, &d.host);
                            h.update(|j| {
                                j.title = title;
                                j.untitled = false;
                                j.dur = ytdlp::dur_label(&info);
                                j.thumb = info.thumbnail.clone();
                                if let Some(sz) = info.filesize {
                                    j.size = mb(sz as f64);
                                }
                                if image {
                                    j.fmt = tr!("{ext} 图片", ext = info.ext.clone().unwrap_or_default().to_uppercase());
                                    j.log(tr!("这是一张图片，照原样保存"));
                                }
                                if let Some(p) = &playlist {
                                    if ytdlp::bilibili_set_of(&j.url).is_some() {
                                        j.log(match (p.index, p.count) {
                                            (Some(i), Some(n)) => tr!("这是分 P 视频里的第 {index} P（共 {n} P），只下载这一 P（全部分 P：{url}）", index = i, n = n, url = p.url),
                                            _ => tr!("这是分 P 视频里的一 P，只下载这一 P（全部分 P：{url}）", url = p.url),
                                        });
                                    } else if let Some(t) = &p.title {
                                        j.log(tr!("这个视频在合集「{title}」里，只下载这一个（整个合集：{url}）", title = t, url = p.url));
                                    } else {
                                        j.log(tr!("这是播放列表里的一个视频，只下载这一个（整个列表：{url}）", url = p.url));
                                    }
                                }
                                j.playlist = playlist;
                                j.probe_args = extra;
                                // 正在直播、要从现在开始录（ytdlp::probe_url 认出来的会标成 is_live）
                                j.live = j.req.record_live && info.live_status.as_deref() == Some("is_live");
                                j.meta = Some(info);
                            });
                        }
                    }
                }
                Engine::Aria2 => {
                    let head = match pre_head.take() {
                        Some(x) => x,
                        None => aria2::head(&ctx.http, &job.url, &req.headers, &ctx.auth.jar()).await?,
                    };
                    if head.content_type.as_deref().map(|c| c.contains("mpegurl")).unwrap_or(false) {
                        eng = Engine::Hls;
                        h.update(|j| j.eng = Engine::Hls);
                    } else {
                        kind_hint = detect::media_kind_of_ext(head.filename.rsplit('.').next().unwrap_or(""));
                        // 重新打开后继续（任务信息没存，要重读）：恢复回来的文件旁边还有 `.aria2` 标记，就是这个任务自己下到一半的，接着写它。
                        // 换成网站给的文件名的话，保存位置里已经有下完的同名文件时（这次的半截当初就叫「x (2).mp4」），
                        // 会另取新名字从头下，上次那半截没人管（0.5.0 发版前 Devin macOS R3，0.4.0 就这样）
                        let resuming = job.path.as_ref().is_some_and(|p| PathBuf::from(format!("{}.aria2", p.display())).exists());
                        if !resuming {
                            aria_name = Some(head.filename.clone());
                        }
                        let info = aria2::probe_info(&head);
                        // 电台流、要从现在开始录：存进「音乐」
                        let live = req.record_live && head.is_stream();
                        if live {
                            kind_hint = "audio";
                        }
                        h.update(|j| {
                            j.live = live;
                            if j.untitled || !j.title.contains(' ') || j.title == d.host {
                                j.title = head.filename.clone();
                                j.untitled = false;
                            }
                            if let Some(s) = head.size {
                                j.size = mb(s as f64);
                            }
                            j.meta = Some(info);
                        });
                    }
                }
                Engine::Hls => {}
            }
            if eng == Engine::Hls {
                let p = hls::probe_live(&ctx.http, &job.url, &req.headers, &ctx.auth.jar(), req.record_live).await?;
                let pick_secs = ctx.settings.pick_seconds as i64;
                h.update(|j| {
                    j.live = p.live;
                    j.dur = p.info.duration.map(clock).unwrap_or_default();
                    j.meta = Some(p.info.clone());
                    if !p.variants.is_empty() {
                        j.vars = p.variants.clone();
                        j.size = j.vars[j.v_idx.min(j.vars.len() - 1)].mb;
                        let list: Vec<&str> = j.vars.iter().map(|v| v.p.as_str()).collect();
                        j.log(tr!("有 {n} 种清晰度可选：{list}", n = j.vars.len(), list = crate::i18n::join(&list)));
                    }
                });
                // 已经指定了清晰度（插件里选好的「1080p」，或 AI 助手传的 quality）：直接用，不再等人选
                let wanted = req.quality.as_deref().filter(|q| !q.is_empty() && *q != "最高可用").and_then(|q| {
                    let vs = &p.variants;
                    vs.iter().position(|v| v.p == q).or_else(|| {
                        let crate::pick::Quality::Side(h) = crate::pick::quality(q)? else { return None };
                        let sides: Vec<Option<u32>> = vs.iter().map(|v| v.p.trim_end_matches('p').parse().ok()).collect();
                        crate::playlist::pick(&sides, h)
                    })
                });
                if let (Some(k), true) = (wanted, p.variants.len() > 1) {
                    let v = p.variants[k].clone();
                    h.update(|j| {
                        j.v_idx = k;
                        j.size = v.mb;
                        j.log(tr!("按指定的清晰度用 {quality}", quality = v.p));
                    });
                    hls_pick = Some((v.uri.clone(), v.audio.clone()));
                } else if p.variants.len() > 1 {
                    h.update(|j| {
                        j.phase = Phase::Pick;
                        j.pick_until = Some(now_ms() + pick_secs * 1000);
                    });
                    let picked = tokio::time::timeout(std::time::Duration::from_secs(pick_secs as u64), pick.notified()).await.is_ok();
                    let v = h.snapshot().vars[h.snapshot().v_idx].clone();
                    h.update(|j| {
                        j.pick_until = None;
                        j.log(if picked { tr!("选择了 {quality}", quality = v.p) } else { tr!("没有选择，自动用 {quality}", quality = v.p) });
                    });
                    hls_pick = Some((v.uri.clone(), v.audio.clone()));
                } else if let Some(v) = p.variants.first() {
                    hls_pick = Some((v.uri.clone(), v.audio.clone()));
                } else {
                    hls_pick = p.media_url.map(|u| (u, None));
                }
            }
        } else if eng == Engine::Hls {
            let j = h.snapshot();
            hls_pick = j.vars.get(j.v_idx).map(|v| (v.uri.clone(), v.audio.clone())).or(Some((j.url.clone(), None)));
        }

        // ---- 2. 下载 ----
        if h.snapshot().gallery.is_some() {
            return self.run_gallery(&h, &ctx, &info_json).await;
        }
        if eng == Engine::YtDlp && ytdlp::Shape::of(h.snapshot().meta.as_ref()).image && !req.audio_only {
            kind_hint = "image";
        }
        if h.snapshot().meta.as_ref().and_then(|m| m.extractor.as_deref()) == Some(CHANNELS) {
            return self.run_channels(&h, &ctx, &info_json).await;
        }
        let out_dir = req
            .output_dir
            .clone()
            .or_else(|| Some(PathBuf::from(&ctx.settings.save_dir)).filter(|p| !p.as_os_str().is_empty()))
            .unwrap_or_else(|| self.paths.dir_for_kind(kind_hint).to_path_buf());
        tokio::fs::create_dir_all(&out_dir).await?;
        // 合集里选出来的：放进合集名字的文件夹。yt-dlp 的中间文件还在保存位置下面，下好了挪进去时才建这个文件夹
        let save_dir = out_dir;
        let out_dir = req.dest(&save_dir);
        if eng != Engine::YtDlp {
            tokio::fs::create_dir_all(&out_dir).await?;
        }
        // 只下一段：知道视频多长时先核对，开始时间超过了长度就不下；结束时间超过了就下到最后
        let section = match req.section {
            Some(mut sec) if kind_hint != "image" => {
                if let Some(d) = h.snapshot().meta.as_ref().and_then(|m| m.duration).filter(|d| *d > 0.0) {
                    if sec.start >= d {
                        return Err(anyhow!(tr!("开始时间 {start} 超过了视频的长度 {dur}", start = crate::util::clock(sec.start.max(1.0)), dur = crate::util::clock(d))));
                    }
                    if sec.end.is_some_and(|e| e >= d) {
                        sec.end = None;
                    }
                }
                // 从 0 开始、结束又超过了时长：其实就是整个视频，按整个下载（不标片段、走平常的下载引擎）。
                // 留着 {start: 0} 的话存进 queue.json，下次打开时过不了 Section::check，这条任务会悄悄丢掉
                if sec.start == 0.0 && sec.end.is_none() {
                    Self::drop_section(&h, sec, tr!("结束时间超过了视频的长度，就是整个视频，整个下载"));
                    None
                } else {
                    Some(sec)
                }
            }
            Some(_) => {
                h.update(|j| j.warn(tr!("这是图片，没有时间段可选，整个下载")));
                None
            }
            None => None,
        };
        h.update(|j| {
            j.phase = Phase::Dl;
            j.req.section = section;
            j.section = section;
            if let Some(sec) = &section {
                j.log(tr!("只下 {range} 这一段", range = sec.label()));
            }
            if let (Engine::Hls, Some(v)) = (j.eng, j.vars.get(j.v_idx)) {
                j.fmt = format!("MP4 · {}", v.p);
            }
            if j.live {
                // 录直播：从这一刻算「已录多久」；录到哪由引擎记下（note_raw），马上存进 queue.json
                let max = j.req.record_max_secs.filter(|s| *s > 0);
                j.rec = Some(Rec { since: now_ms(), out: Some(out_dir.clone()), max, ..Default::default() });
                j.size = 0.0;
                j.got = 0.0;
                match max {
                    Some(s) => j.log(tr!("开始录直播，最多录 {limit}，录满自动停止并保存（也可以提前点「停止并保存」）", limit = limit_label(s))),
                    None => j.log(tr!("开始录直播，录到你点「停止并保存」为止")),
                }
            } else {
                j.log(tr!("开始下载§任务记录"));
            }
        });
        // 开始下载时存一次 queue.json：下载中退出，重新打开时照旧暂停、等用户点继续（还记着「读取信息」的话会自己重新开始）；
        // 录直播要马上记下开始录了
        self.persist_queue();
        // socks 代理：yt-dlp 自己的请求认 socks，但这两步它会交给 ffmpeg 去读网络地址（只下一段、录 M3U8 的直播），
        // ffmpeg 不认 socks、给了也是直连。明说这一步做不了，不悄悄直连
        if eng == Engine::YtDlp && ctx.tools.proxy().socks_for(&job.url) {
            let protocol = std::fs::read(&info_json).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v["protocol"].as_str().map(str::to_string));
            if let Some(step) = ytdlp_ffmpeg_step(h.snapshot().live, section.is_some(), protocol.as_deref()) {
                if section.is_some() {
                    h.update(|j| j.warn(tr!("也可以去掉时间段整个下载，下完在素材库里剪出这一段")));
                }
                return Err(crate::net::no_socks(&step, &job.url).into());
            }
        }
        let raw = if eng == Engine::YtDlp { std::fs::read(&info_json).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) } else { None };
        // 去掉赞助片段：先查好标注，下完再剪。素材库里已有的那一份是不是按同样的要求剪过的，也靠它分
        let skip = self.sponsor_marks(&h, &ctx, raw.as_ref()).await;
        // 同一条视频、同一档清晰度以前下过，文件还在保存位置里：直接用它，不重新下
        let have = if eng == Engine::YtDlp {
            let snap = h.snapshot();
            let side = raw.and_then(|v| ytdlp::wanted_side(&req, &v, no_watermark)).or_else(|| {
                let m = snap.meta.as_ref()?;
                let best = m.width?.min(m.height?);
                Some(ytdlp::picked_side(&req).map_or(best, |q| q.min(best)))
            });
            self.same_download(&snap, &out_dir, side, skip.as_ref().map(|s| s.kinds.as_slice()))
        } else {
            None
        };
        if let Some(c) = have.as_ref().and_then(|a| crate::sponsor::of(self, a.id)) {
            note_sponsor(&h, &c);
        }
        let ready = match &have {
            Some(a) if a.path.is_file() => self.still_good(&h.snapshot(), &ctx.tools, &a.path).await,
            _ => false,
        };
        let out = match eng {
            Engine::YtDlp if ready => {
                ytdlp::note_reused(&h);
                crate::engine::Output { path: have.as_ref().map(|a| a.path.clone()).unwrap_or_default(), format_done: true, reused: true }
            }
            Engine::YtDlp => {
                let mut ij = info_json.exists().then_some(info_json.as_path()).filter(|p| {
                    // 信息里的直链一般几小时后过期，太旧就重新解析
                    std::fs::metadata(p).and_then(|m| m.modified()).map(|t| t.elapsed().map(|e| e.as_secs() < 1800).unwrap_or(false)).unwrap_or(false)
                });
                // 抖音：信息太旧（排队、暂停久了）时 yt-dlp 自己重新解析会失败，从看不见的网页重新读一次（douyin.rs）
                if ij.is_none() && (crate::douyin::handles(&ctx.tools, &job.url) || crate::douyin::live::is_link(&job.url) || (req.record_live && crate::douyin::is_short(&job.url))) {
                    h.update(|j| j.log(tr!("正在读取视频信息")));
                    let nh = h.clone();
                    let note = move |s: String| {
                        nh.update(|j| j.warn(s));
                    };
                    let pr = ytdlp::ProbeReq { url: &job.url, headers: &req.headers, item: req.playlist_item, record_live: req.record_live, note: &note, auth: None, extra: vec![] };
                    if let ytdlp::Probed::Video { info, mut raw, .. } = ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await? {
                        ytdlp::prepare_info(&mut raw);
                        tokio::fs::write(&info_json, serde_json::to_vec(&raw).unwrap_or_default()).await?;
                        h.update(|j| j.meta = Some(info));
                        ij = Some(info_json.as_path());
                    }
                }
                let tmp = ytdlp::temp_dir(&save_dir, &job.url, req.playlist_item, req.stream.as_deref());
                h.update(|j| j.tmp = Some(tmp));
                match ytdlp::download(&ctx, &job.url, ij, &out_dir, no_watermark).await {
                    // YouTube 下载时偶发 403：读取阶段有「换一组客户端」，下载阶段也来一次，还不行才说要验证（FIXES 第 17 项）
                    Err(e) if ytdlp::is_youtube(&job.url) && !h.snapshot().probe_args.iter().any(|a| a.contains("player_client")) && crate::errors::failure_in(&e).is_some_and(|f| f.code == crate::errors::ErrorCode::NeedVerify && f.raw.contains("403")) => {
                        h.update(|j| j.warn(tr!("YouTube 拒绝了下载（403），换一组客户端（{clients}）重新读取，再下一次", clients = ytdlp::YT_ALT_CLIENTS)));
                        let nh = h.clone();
                        let note = move |s: String| {
                            nh.update(|j| j.warn(s));
                        };
                        let pr = ytdlp::ProbeReq { url: &job.url, headers: &req.headers, item: req.playlist_item, record_live: req.record_live, note: &note, auth: Some(&ctx.auth).filter(|a| !a.is_empty()), extra: ytdlp::alt_clients() };
                        let ytdlp::Probed::Video { info, mut raw, extra, .. } = ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await? else {
                            return Err(e);
                        };
                        ytdlp::strip_auth_cookies(&mut raw, &ctx.auth);
                        ytdlp::prepare_info(&mut raw);
                        tokio::fs::write(&info_json, serde_json::to_vec(&raw).unwrap_or_default()).await?;
                        h.update(|j| {
                            j.probe_args = extra;
                            j.meta = Some(info);
                        });
                        ytdlp::download(&ctx, &job.url, Some(&info_json), &out_dir, no_watermark).await?
                    }
                    r => r?,
                }
            }
            Engine::Aria2 => {
                let name = aria_name.ok_or_else(|| anyhow!(tr!("没有拿到文件名")))?;
                // 这个任务开始前就记着这个文件（暂停过、重开 Captae 恢复的）：是它自己的半截，可以接着写
                let own = job.path.as_deref() == Some(out_dir.join(&name).as_path());
                // 写到哪个文件由 aria2::download 定好（同名的已经有了就换名字）再记到任务上：先记了，在那之前取消会把别人的同名文件删掉
                //（2026-12-08 安全扫描 F25）
                aria2::download(&ctx, &job.url, &out_dir, &name, own).await?
            }
            Engine::Hls => {
                let (media, audio) = hls_pick.ok_or_else(|| anyhow!(tr!("没有可用的清晰度")))?;
                let snap = h.snapshot();
                let base = snap.req.page_title.clone().or(snap.meta.as_ref().and_then(|m| m.title.clone())).unwrap_or_else(|| snap.title.trim_end_matches(".m3u8").to_string());
                let tpl = &ctx.settings.name_template;
                let name = if crate::naming::custom(tpl) {
                    let mut f = crate::naming::Fields::of(snap.meta.as_ref(), &base, snap.req.page_url.as_deref().unwrap_or(&snap.url));
                    // 选好的那一档（读取时记的是最高那档）；没写多大的（「默认」）就空着
                    if let Some(v) = snap.vars.get(snap.v_idx) {
                        f.quality = Some(v.p.clone()).filter(|p| p.strip_suffix('p').is_some_and(|n| n.parse::<u32>().is_ok())).unwrap_or_default();
                    }
                    let p = crate::naming::render(tpl, &f, "");
                    if let Some(d) = p.parent() {
                        tokio::fs::create_dir_all(out_dir.join(d)).await?;
                    }
                    format!("{}.mp4", p.display())
                } else {
                    format!("{}.mp4", crate::util::safe_name(&base))
                };
                let target = crate::util::unique_path(out_dir.join(name));
                if snap.live {
                    hls::record(&ctx, &media, audio.as_deref(), &target).await?
                } else {
                    hls::download(&ctx, &media, audio.as_deref(), &target).await?
                }
            }
        };
        let _ = tokio::fs::remove_file(&info_json).await;
        let mut path = out.path.clone();

        // ---- 2.5 只下一段：直链和 M3U8 没法只下一段，整个下完以后截出这一段（同素材库的剪辑），只留片段 ----
        if let (Some(sec), false) = (section, eng == Engine::YtDlp) {
            path = self.cut_section(&h, &ctx.tools, &path, sec).await?;
        }

        // ---- 2.6 去掉赞助片段。剪不了时整个保存，不让下好的视频白下 ----
        let mut cuts = None;
        if let (Some(s), false) = (&skip, out.reused) {
            cuts = self.cut_sponsors(&h, &path, s).await?;
        }

        // ---- 3. 后处理：格式 ----
        // yt-dlp 只有在装不进 MP4、按原格式重下时才会 format_done = false（FIXES 第 16 项）：没选格式时默认就是 MP4，照样转
        let want = req.format.clone().or_else(|| (eng == Engine::YtDlp && !req.audio_only).then(|| "MP4".to_string())).filter(|f| f != "保持原格式");
        if let (false, Some(f)) = (out.format_done, want) {
            let cur = path.extension().map(|e| e.to_string_lossy().to_ascii_uppercase()).unwrap_or_default();
            let is_video = detect::media_kind_of_ext(&cur.to_lowercase()) == "video";
            if is_video && !f.eq_ignore_ascii_case(&cur) {
                h.update(|j| {
                    j.phase = Phase::Post;
                    j.merge = 0.0;
                    j.speed = 0.0;
                    j.log(tr!("正在转成 {format}", format = f));
                });
                let h2 = h.clone();
                let on = move |p: f64| {
                    h2.update(|j| j.merge = p * 100.0);
                };
                // 要 MP4：编码装得下的照搬、只转声音（issue #18，原来整个重新编码）；别的格式照旧转换
                let newp = if f.eq_ignore_ascii_case("MP4") {
                    crate::ffmpeg::into_mp4(&ctx.tools, &path, on).await?
                } else {
                    crate::ffmpeg::convert(&ctx.tools, &path, &f, None, vec![], on).await?
                };
                let _ = tokio::fs::remove_file(&path).await;
                path = newp;
            }
        }

        // ---- 3.2 把标题、封面、章节写进文件。直链下的是网站给的原文件，不动它 ----
        if !out.reused && eng != Engine::Aria2 && kind_hint != "image" {
            let snap = h.snapshot();
            // M3U8 自己没有标题：插件带来了网页标题才写
            let title = snap.req.page_title.as_deref().filter(|_| eng == Engine::Hls);
            // 这时候暂停、取消，任务上还没记着这个文件：不删的话留在保存位置里没人管，接着下又会多出一份
            let mine = crate::tasks::Partial::new(&path);
            crate::tagging::apply(&ctx, &path, title, cuts.as_ref()).await;
            mine.keep();
        }
        // 对象存储：同一条视频以前下的那一份在存储里、本地没有。新下的和它一样大就还用原来的名字（还是那条素材），不多出一条
        if let Some(old) = have.as_ref().filter(|a| !out.reused && !a.path.exists() && self.stored(&a.path).is_some_and(|s| std::fs::metadata(&path).is_ok_and(|m| m.len() == s.size))) {
            if tokio::fs::rename(&path, &old.path).await.is_ok() {
                path = old.path.clone();
            }
        }

        // ---- 3.5 核对、4. 入库 ----
        // 对象存储：下载工具自己定的文件名可能落在别的素材还用着的名字上（storage/ 的 settle_name）
        let path = if out.reused { path } else { self.settle_name(&path).await };
        let (asset_id, media) = self.check_and_ingest(&h, &ctx.tools, &path, !out.reused).await?;
        // 剪了哪些跟着素材记下来：网站字幕靠它对时间（sponsor.rs）。同一个文件名重新下过的，以前记的要换掉
        if !out.reused {
            crate::sponsor::remember(self, asset_id, cuts.as_ref());
        }

        // ---- 5. 预设里下载之后的步骤 ----
        if let Some(p) = preset {
            h.update(|j| {
                j.phase = Phase::Post;
                j.log(tr!("正在执行预设「{name}」", name = p.name));
            });
            let res = crate::presets::run_post(self, &p, asset_id, Some(h.clone())).await?;
            if let Some(last) = res.last() {
                h.update(|j| j.path = Some(last.clone()));
            }
        }

        self.stash_for_job(&h, asset_id).await;
        self.finish_done(&h, &path, asset_id, media.as_ref());
        Ok(())
    }

    /// 图集：一张一张下进「图片 › Captae › 帖子标题」（01.jpg、02.jpg……），每张一条素材，来源都是这条帖子；实况的视频（配成苹果实况照片的 .mov）挂在那张图下面。
    /// 有没下成的：任务照样算完成，写「N 张没下成」，「重试这 N 张」重新读一次帖子、只下缺的（下好的按文件名认）。一张都没下成才算失败
    async fn run_gallery(&self, h: &JobHandle, ctx: &Ctx, info_json: &Path) -> Result<()> {
        let snap = h.snapshot();
        let g: crate::engine::gallery::Gallery = match tokio::fs::read(info_json).await.ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(g) => g,
            None => {
                // 存的图集信息没了（排队时 Captae 重开过）：再读一次
                let nh = h.clone();
                let note = move |s: String| {
                    nh.update(|j| j.warn(s));
                };
                let pr = ytdlp::ProbeReq { url: &snap.url, headers: &snap.req.headers, item: None, record_live: false, note: &note, auth: Some(&ctx.auth).filter(|a| !a.is_empty()), extra: vec![] };
                match ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await? {
                    ytdlp::Probed::Gallery(g) => g,
                    _ => bail!(tr!("这条帖子现在读出来不是图集了，重新粘一次链接试试")),
                }
            }
        };
        let n = g.items.len();
        let base = snap.req.output_dir.clone().or_else(|| Some(PathBuf::from(&ctx.settings.save_dir)).filter(|p| !p.as_os_str().is_empty())).unwrap_or_else(|| self.paths.dir_for_kind("image").to_path_buf());
        let base = snap.req.dest(&base);
        // 重试：接着放进上次的文件夹
        let dir = match snap.path.clone().filter(|p| p.is_dir()) {
            Some(d) => d,
            None => {
                let tpl = &ctx.settings.name_template;
                let name = if crate::naming::custom(tpl) {
                    crate::naming::render(tpl, &crate::naming::Fields::of(snap.meta.as_ref(), &snap.title, &snap.url), "")
                } else {
                    PathBuf::from(crate::util::safe_name(&snap.title))
                };
                crate::util::unique_path(base.join(name))
            }
        };
        tokio::fs::create_dir_all(&dir).await?;
        h.update(|j| {
            j.phase = Phase::Dl;
            j.path = Some(dir.clone());
            j.got = 0.0;
            j.gallery = Some(crate::model::GalleryState { n, done: 0, live: g.live_count(), failed: 0 });
            j.log(tr!("开始下载§任务记录"));
            // 预设里下载之后的步骤（转换、字幕……）对一组图不适用：跳过，记一句
            if j.req.preset.is_some() {
                j.warn(tr!("这是图集，预设里下载之后的步骤不做"));
            }
        });
        self.persist_queue();
        let h2 = h.clone();
        let (mut done, mut bad) = (0usize, 0usize);
        let started = std::time::Instant::now();
        let env = crate::engine::gallery::Env::of(ctx);
        let res = crate::engine::gallery::download(&env, &g, &dir, |_, ok, bytes| {
            if ok {
                done += 1;
            } else {
                bad += 1;
            }
            // 速度按从开始到现在的平均算（一张一张整个下，没有逐块的进度）
            let secs = started.elapsed().as_secs_f64().max(0.5);
            h2.update(|j| {
                if let Some(s) = j.gallery.as_mut() {
                    s.done = done;
                    s.failed = bad;
                }
                j.got = mb(bytes as f64);
                j.speed = j.got / secs;
            });
        })
        .await;
        h.update(|j| j.speed = 0.0);
        // 入库：每张一条；实况视频是那张图的子素材。已经在库里的（重试时）按路径认，不重复
        let snap = h.snapshot();
        let (mut first, mut failed, mut live) = (None, 0usize, 0usize);
        for (k, r) in res.iter().enumerate() {
            let Some(got) = r else {
                failed += 1;
                continue;
            };
            let id = self.ingest_gallery_item(&snap, &g, k, &got.image, None).await?;
            first.get_or_insert(id);
            if let Some(v) = &got.live {
                self.ingest_gallery_item(&snap, &g, k, v, Some(id)).await?;
                live += 1;
            }
        }
        let Some(first) = first else {
            h.update(|j| j.gallery = Some(crate::model::GalleryState { n, done: 0, live: 0, failed: n }));
            return Err(anyhow!(crate::errors::Failure::new(crate::errors::ErrorCode::Network, tr!("这条帖子的图一张都没下成，过一会儿再试"), format!("gallery: all {n} failed: {}", g.page))));
        };
        let total: u64 = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0);
        h.update(|j| {
            j.gallery = Some(crate::model::GalleryState { n, done: n - failed, live, failed });
            j.size = mb(total as f64);
            j.got = j.size;
            j.asset_id = Some(first);
            if failed > 0 {
                j.warn(tr!("{n} 张没下成，可以点「重试」只下这几张", n = failed));
            }
        });
        let _ = tokio::fs::remove_file(info_json).await;
        // 图集：这个文件夹下面的每一张各是一条素材，一条条传
        for id in self.lib.ids_under(&dir).unwrap_or_default() {
            self.stash_for_job(h, id).await;
        }
        self.finish_done(h, &dir, first, None);
        Ok(())
    }

    /// 微信视频号：直链下载（aria2，没有就 Rust 自己下），下完用 ISAAC64 解开开头 128KB（isaac64.rs），解开的开头要是 ftyp 才算对，再入库
    async fn run_channels(&self, h: &JobHandle, ctx: &Ctx, info_json: &Path) -> Result<()> {
        // 存的解析结果：半小时以内的才用（视频地址带的 token 会过期）；没有、太旧了就重新解析
        let recent = std::fs::metadata(info_json).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < CHANNELS_URL_FRESH_SECS);
        let stored: Option<crate::channels::Video> = if recent { tokio::fs::read(info_json).await.ok().and_then(|b| serde_json::from_slice(&b).ok()) } else { None };
        let v: crate::channels::Video = match stored {
            Some(v) => v,
            None => {
                // 存的信息没了、太旧了（排队、暂停了很久，地址过期了）：再解析一次，和上次的比，是同一个文件就接着下
                let snap = h.snapshot();
                let nh = h.clone();
                let note = move |s: String| {
                    nh.update(|j| j.warn(s));
                };
                let pr = ytdlp::ProbeReq { url: &snap.url, headers: &snap.req.headers, item: None, record_live: false, note: &note, auth: Some(&ctx.auth).filter(|a| !a.is_empty()), extra: vec![] };
                let v = match ytdlp::probe_url(&ctx.tools, &ctx.http, &pr).await? {
                    ytdlp::Probed::Channels(v) => v,
                    _ => bail!(tr!("元宝的解析方式变了，暂时下不了微信视频号")),
                };
                channels_keep_or_drop(h, info_json, &v).await;
                let _ = tokio::fs::write(info_json, serde_json::to_vec(&v).unwrap_or_default()).await;
                v
            }
        };
        let snap = h.snapshot();
        // 存哪：和普通视频一样（选了「只要声音」也是整段 MP4，不放进「音乐」）
        let req = &snap.req;
        let out_dir = req.output_dir.clone().or_else(|| Some(PathBuf::from(&ctx.settings.save_dir)).filter(|p| !p.as_os_str().is_empty())).unwrap_or_else(|| self.paths.dir_for_kind("video").to_path_buf());
        let out_dir = req.dest(&out_dir);
        tokio::fs::create_dir_all(&out_dir).await?;
        // 转格式、只要声音、只下一段、预设里下载之后的步骤：视频号照原样存成 MP4，不做，说一句
        if req.audio_only || req.section.is_some() || req.preset.is_some() || req.format.as_deref().is_some_and(|f| !f.eq_ignore_ascii_case("mp4") && f != "保持原格式") {
            h.update(|j| j.warn(tr!("微信视频号照原样存成 MP4：不转格式、不只下一段，预设里下载之后的步骤也不做")));
        }
        // 接着下：上次的文件还在（暂停、让出位置、重开 Captae、重新解析出的是同一个文件）就用同一个名字，
        // aria2 和 Rust 自己下载都认旁边的 .aria2 标记接着下。换了文件的在 channels_keep_or_drop 里已经删了、清了 path
        let tpl = &ctx.settings.name_template;
        let name = if crate::naming::custom(tpl) {
            let mut f = crate::naming::Fields::of(snap.meta.as_ref(), &v.title, &snap.url);
            f.quality = crate::naming::quality(v.width, v.height);
            format!("{}.mp4", crate::naming::render(tpl, &f, "").display())
        } else {
            format!("{}.mp4", crate::util::safe_name(&v.title))
        };
        let target = snap.path.clone().filter(|p| p.starts_with(&out_dir) && p.extension().is_some_and(|e| e == "mp4")).unwrap_or_else(|| crate::util::unique_path(out_dir.join(&name)));
        // 自定义的名字可能带子文件夹
        let dir = target.parent().unwrap_or(&out_dir).to_path_buf();
        tokio::fs::create_dir_all(&dir).await?;
        let ctl = PathBuf::from(format!("{}.aria2", target.display()));
        // 上次已经下完（没有 .aria2 标记了），只是没来得及解开、入库：不再下
        let done_before = snap.path.as_deref() == Some(target.as_path()) && target.is_file() && !ctl.exists();
        let path = if done_before {
            target
        } else {
            let fname = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(name);
            let aria = ctx.tools.has(crate::tools::Tool::Aria2);
            h.update(|j| {
                j.phase = Phase::Dl;
                // 交给 aria2::download 的，由它定好名字再记（F25，见上面 Engine::Aria2 那一段）
                if !aria {
                    j.path = Some(target.clone());
                }
                j.log(tr!("开始下载§任务记录"));
            });
            self.persist_queue();
            let got = if aria { aria2::download(ctx, &v.url, &dir, &fname, snap.path.as_deref() == Some(target.as_path())).await } else { crate::engine::direct::run(ctx, &v.url, &target).await };
            // 视频地址过期（CDN 回 400 / 401 / 403 / 404）：说清楚；存的解析结果标成旧的，点「重试」会重新解析
            got.map_err(|e| {
                let f = crate::errors::from_anyhow(&e, &snap.url);
                if matches!(f.code, crate::errors::ErrorCode::NeedVerify | crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::Unavailable) {
                    let _ = std::fs::File::options().write(true).open(info_json).and_then(|f| f.set_modified(std::time::SystemTime::UNIX_EPOCH));
                    anyhow!(crate::errors::Failure::new(crate::errors::ErrorCode::Network, tr!("视频号的视频地址过期了，点「重试」会重新解析"), f.raw))
                } else {
                    e
                }
            })?
            .path
        };
        // 解开开头 128KB：先在内存里解、核对开头是 ftyp 才写回；已经是 ftyp 的（上次解过了）不再解
        let key = v.decode_key;
        let p2 = path.clone();
        match tokio::task::spawn_blocking(move || decrypt_file(&p2, key)).await? {
            Ok(true) => {
                h.update(|j| j.log(tr!("解开了视频号的加密")));
            }
            Ok(false) => {}
            Err(e) => {
                let _ = tokio::fs::remove_file(&path).await;
                return Err(e);
            }
        }
        let _ = tokio::fs::remove_file(info_json).await;
        crate::tagging::apply(ctx, &path, None, None).await;
        let (asset_id, media) = self.check_and_ingest(h, &ctx.tools, &path, true).await?;
        self.stash_for_job(h, asset_id).await;
        self.finish_done(h, &path, asset_id, media.as_ref());
        Ok(())
    }

    /// 图集里的一张（或它的实况视频）进素材库：标题「帖子标题 · 3/9」，来源是这条帖子
    async fn ingest_gallery_item(&self, job: &Job, g: &crate::engine::gallery::Gallery, k: usize, path: &Path, parent: Option<i64>) -> Result<i64> {
        if let Ok(Some(a)) = self.lib.by_path(path) {
            return Ok(a.id);
        }
        let tools = self.toolbox();
        let probe = crate::ffmpeg::probe(&tools, path).await.unwrap_or_default();
        let kind = if probe.kind.is_empty() { detect::media_kind_of_ext(&path.extension().unwrap_or_default().to_string_lossy()).to_string() } else { probe.kind.clone() };
        let thumb = if kind == "video" || kind == "image" {
            let t = self.paths.thumbs.join(format!("{}.jpg", crate::util::stamp()));
            crate::ffmpeg::thumbnail(&tools, path, &kind, probe.duration, &t).await.ok().map(|_| t)
        } else {
            None
        };
        let n = g.items.len();
        let a = NewAsset {
            kind,
            // 实况图的视频（挂在那张图下面）：标题后面加「· 实况」，素材库里和那张图分得开（Devin 在 Windows 上实测时同名两条不好认）
            title: match parent {
                Some(_) => tr!("{title} · 实况", title = format!("{} · {}/{n}", job.title, k + 1)),
                None => format!("{} · {}/{n}", job.title, k + 1),
            },
            description: String::new(),
            source_url: job.url.clone(),
            page_url: g.page.clone(),
            site: g.site.clone(),
            uploader: g.author.clone().unwrap_or_default(),
            path: path.to_path_buf(),
            format: probe.format.clone(),
            width: probe.width,
            height: probe.height,
            duration: probe.duration,
            size: tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0),
            thumb,
            tags: vec![],
            parent_id: parent,
            live: false,
            clip: false,
        };
        let id = self.lib.add(&a)?;
        if parent.is_none() {
            crate::categorize::on_added(self, id);
        }
        Ok(id)
    }

    /// 这个任务不再只下一段（其实是整个视频、截不了）：去掉时间段，入库时就不当成片段、标题不带时间段；
    /// 任务上 `fmt` 里的「只下 …」也去掉，记一句为什么
    fn drop_section(h: &JobHandle, sec: Section, why: String) {
        let tail = format!(" · {}", tr!("只下 {range}", range = sec.label()));
        h.update(|j| {
            j.section = None;
            j.req.section = None;
            if let Some(f) = j.fmt.strip_suffix(&tail) {
                j.fmt = f.to_string();
            }
            j.warn(why);
        });
    }

    /// 直链、M3U8 下完的整个文件：截出要的那一段，删掉整个文件，返回片段的路径。
    /// 图片、读不出时长、截失败时整个保存（不标片段），不让下好的整个文件白下
    async fn cut_section(&self, h: &JobHandle, tools: &Toolbox, full: &Path, sec: Section) -> Result<PathBuf> {
        let info = crate::ffmpeg::probe(tools, full).await?;
        let Some(d) = info.duration.filter(|d| *d > 0.0 && info.kind != "image") else {
            Self::drop_section(h, sec, tr!("这个文件不知道有多长，没法截一段，整个保存"));
            return Ok(full.to_path_buf());
        };
        if sec.start >= d {
            let _ = tokio::fs::remove_file(full).await;
            return Err(anyhow!(tr!("开始时间 {start} 超过了视频的长度 {dur}", start = crate::util::clock(sec.start.max(1.0)), dur = crate::util::clock(d))));
        }
        // 直链下载前多半读不到时长，下载那一步认不出「从 0 开始、结束超过时长」：这里再认一次，就是整个视频，不截、不标片段
        if sec.start == 0.0 && sec.end.is_none_or(|e| e >= d) {
            Self::drop_section(h, sec, tr!("结束时间超过了视频的长度，就是整个视频，整个下载"));
            return Ok(full.to_path_buf());
        }
        h.update(|j| {
            j.phase = Phase::Post;
            j.merge = 0.0;
            j.speed = 0.0;
            j.log(tr!("下载完了整个文件，正在截出 {range} 这一段", range = sec.label()));
        });
        let o = crate::ffmpeg::TrimOpts { start: sec.start, end: sec.end.map_or(d, |e| e.min(d)), precise: sec.precise, ..Default::default() };
        let h2 = h.clone();
        match crate::ffmpeg::trim(tools, full, &o, None, vec![], move |p| {
            h2.update(|j| j.merge = p * 100.0);
        })
        .await
        {
            Ok(part) => {
                let _ = tokio::fs::remove_file(full).await;
                Ok(part)
            }
            // Captae 正在退出：ffmpeg 是被结束的，照旧算没下完（下次打开重新下）
            Err(e) if crate::tools::quitting() => {
                let _ = tokio::fs::remove_file(full).await;
                Err(e)
            }
            // 截失败（编码截不了、文件有点坏、磁盘满……）：整个文件已经下好了，整个保存并说明，不删掉让人从头再下
            Err(e) => {
                tracing::warn!("截取一段失败，整个保存：{e:#}");
                Self::drop_section(h, sec, tr!("截不出 {range} 这一段（{err}），整个保存", range = sec.label(), err = crate::errors::from_anyhow(&e, "").message));
                Ok(full.to_path_buf())
            }
        }
    }

    /// 这个任务要去掉的赞助片段。None：不用去（没开、不是 YouTube、没人标过、查不到）。查不到时在任务上说明，照常下整个视频
    async fn sponsor_marks(&self, h: &JobHandle, ctx: &Ctx, raw: Option<&serde_json::Value>) -> Option<Skip> {
        let job = h.snapshot();
        // 重试、接着下时重新算
        h.update(|j| j.sponsor = None);
        if !job.req.skip_sponsors.unwrap_or(ctx.settings.skip_sponsors) || job.live || job.req.record_live || job.eng != Engine::YtDlp {
            return None;
        }
        let id = match raw {
            Some(r) if r["extractor_key"].is_string() => (r["extractor_key"] == "Youtube").then(|| r["id"].as_str().map(str::to_string)).flatten(),
            _ => ytdlp::youtube_id(&job.url),
        };
        let Some(id) = id else {
            // 设置里一直开着的，下别的网站时不用每次都说
            if job.req.skip_sponsors == Some(true) {
                h.update(|j| j.warn(tr!("只有 YouTube 的视频能去掉赞助片段，这个整个下载")));
            }
            return None;
        };
        // 只下一段：标注是整条视频的时间，这一段又是照用户选的，不动它。自己写的参数可能已经在剪（--sponsorblock-remove、--download-sections）
        if job.req.section.is_some() || job.req.raw_args.as_ref().is_some_and(|a| a.iter().any(|x| ["sponsorblock", "section", "remove-chapters"].iter().any(|k| x.contains(k)))) {
            return None;
        }
        let kinds = crate::sponsor::kinds(&ctx.settings.sponsor_kinds);
        if kinds.is_empty() {
            return None;
        }
        match crate::sponsor::lookup(&ctx.http, &id, job.meta.as_ref().and_then(|m| m.duration).filter(|d| *d > 0.0), &kinds).await {
            Ok(m) if m.is_empty() => {
                h.update(|j| j.log(tr!("SponsorBlock 上没有人标过这个视频的赞助片段，整个下载")));
                None
            }
            Ok(marks) => Some(Skip { marks, kinds }),
            Err(e) => {
                tracing::warn!("SponsorBlock 查不到：{e:#}");
                h.update(|j| j.warn(tr!("连不上 SponsorBlock，查不到哪里是赞助片段，整个下载")));
                None
            }
        }
    }

    /// 把下好的文件里的赞助片段剪掉，还叫原来的名字。剪不了时整个保存并说明
    async fn cut_sponsors(&self, h: &JobHandle, full: &Path, s: &Skip) -> Result<Option<crate::sponsor::Cuts>> {
        h.update(|j| {
            j.phase = Phase::Post;
            j.merge = 0.0;
            j.speed = 0.0;
            j.log(tr!("下载完了，正在剪掉赞助片段"));
            j.sponsor = None;
        });
        // 剪的时候任务被取消、Captae 退出：这个文件还没记到任务上，靠它删掉，不留在保存位置里
        let guard = crate::tasks::Partial::new(full);
        let page = h.snapshot().meta.as_ref().and_then(|m| m.duration);
        let h2 = h.clone();
        match crate::sponsor::cut(self, full, page, &s.marks, &s.kinds, move |p| {
            h2.update(|j| j.merge = p * 100.0);
        })
        .await
        {
            Ok(c) => {
                guard.keep();
                if c.count() == 0 {
                    h.update(|j| j.log(tr!("标出来的赞助片段都太短，没有剪")));
                } else {
                    h.update(|j| j.log(tr!("去掉了 {n} 处赞助片段，一共 {dur}", n = c.count(), dur = crate::util::clock(c.removed()))));
                }
                note_sponsor(h, &c);
                Ok(Some(c))
            }
            // Captae 正在退出：ffmpeg 是被结束的，照旧算没下完（下次打开重新下）
            Err(e) if crate::tools::quitting() => Err(e),
            Err(e) => {
                guard.keep();
                tracing::warn!("赞助片段剪不掉，整个保存：{e:#}");
                h.update(|j| j.warn(tr!("赞助片段剪不掉（{err}），整个保存", err = crate::errors::from_anyhow(&e, "").message)));
                Ok(None)
            }
        }
    }

    /// 保存位置里已经有这个任务要下的那条视频（素材库里记着：同一个链接、时长对得上、格式和清晰度一样、还叫原来的名字）：以前下好的那条素材。
    /// 只认素材库里有记录的：光是文件名一样的可能是另一条视频，也可能是用户自己的文件。
    /// 对象存储下文件可能不在本地。只下一段的、录直播、自己加了参数的不认，照常下；
    /// 点名要了某一路的（`stream`）也不认：素材库不记编码和码率，分不出是不是同一路。
    /// `skip`：这次要去掉哪几种赞助片段，只认按同样几种剪过的；不用去的只认完整的
    fn same_download(&self, job: &Job, out_dir: &Path, side: Option<u32>, skip: Option<&[String]>) -> Option<crate::library::Asset> {
        let req = &job.req;
        if job.live || req.record_live || req.section.is_some() || req.stream.is_some() || req.raw_args.as_ref().is_some_and(|a| !a.is_empty()) {
            return None;
        }
        let meta = job.meta.as_ref()?;
        let title = meta.title.as_deref()?;
        let ext = ytdlp::final_ext(req, Some(meta))?;
        let tpl = self.settings().name_template;
        let by_tpl = Some(crate::naming::Fields::of(Some(meta), title, &job.url)).filter(|f| crate::naming::needed(&tpl, f));
        // 自定义了文件名、标题太长留住分集名的：按模板算出来就是这个名字的（可能在子文件夹里）也算
        let named = |p: &Path, a: &crate::library::Asset| {
            let Some(mut f) = by_tpl.clone() else { return false };
            f.quality = crate::naming::quality(a.width, a.height);
            crate::naming::is_named(p.strip_prefix(out_dir).unwrap_or(p), &crate::naming::render(&tpl, &f, ""))
        };
        let direct = |p: &Path| p.parent() == Some(out_dir) && p.file_stem().is_some_and(|s| ytdlp::named_after(&s.to_string_lossy(), title));
        self.lib
            .files_under(out_dir)
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, p)| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(&ext)) && (by_tpl.is_some() || direct(p)))
            .filter_map(|(id, _)| self.lib.get(id).ok().flatten())
            .filter(|a| direct(&a.path) || named(&a.path, a))
            .find(|a| {
                if a.parent_id.is_some() || a.live || a.clip || !same_quality(a, req, side) {
                    return false;
                }
                let cuts = crate::sponsor::of(self, a.id);
                match (&cuts, skip) {
                    (Some(c), Some(k)) if c.kinds == k => {}
                    // 查到了标注但是都太短、没剪的，就是完整的视频
                    (Some(c), None) if c.count() == 0 => {}
                    (None, None) => {}
                    _ => return false,
                }
                same_video(a, job, cuts.map(|c| c.dur))
            })
    }

    /// 以前下好的文件还能用：读得出来、不是只有试看的一小段（ffprobe 不在、启动不了时没法核对，当成能用）
    async fn still_good(&self, job: &Job, tools: &Toolbox, path: &Path) -> bool {
        match crate::ffmpeg::probe(tools, path).await {
            Ok(p) => usable(&p) && preview_after(job, &p).is_none(),
            Err(e) => crate::errors::from_anyhow(&e, &job.url).code == crate::errors::ErrorCode::Tool,
        }
    }

    /// 下载完（或者录完）的文件：核对下到的是不是媒体、是不是只有试看片段（FIXES 第 7、8、9 项），再入库，
    /// 任务上记下文件、素材编号和封面。返回素材编号和 ffprobe 读到的信息。
    /// `mine`：文件是这个任务写的。核对没过时只删自己写的（2026-12-08 安全扫描 F15：保存位置里原来就有的同名文件，网页说个假时长就能让它被删掉）
    async fn check_and_ingest(&self, h: &JobHandle, tools: &Toolbox, path: &Path, mine: bool) -> Result<(i64, Option<crate::ffmpeg::Probe>)> {
        // 以前只看下载工具的退出码：网页、HTML 当成 .mp4 进了素材库，会员节目只下到 5 分钟试看也当成完整的
        let snap = h.snapshot();
        let drop_it = || async {
            if mine {
                let _ = tokio::fs::remove_file(path).await;
            }
        };
        let media = match crate::ffmpeg::probe(tools, path).await {
            Ok(p) => Some(p),
            // ffprobe 本身不在、启动不了：没法核对，照旧入库
            Err(e) if crate::errors::from_anyhow(&e, &snap.url).code == crate::errors::ErrorCode::Tool => None,
            Err(e) => {
                drop_it().await;
                return Err(not_media(&tr!("ffprobe 读不了 {path}：{error}", path = path.display(), error = format!("{e:#}"))).into());
            }
        };
        if let Some(p) = &media {
            if !usable(p) {
                drop_it().await;
                return Err(not_media(&format!("ffprobe: kind={} format={} size={:?}x{:?} duration={:?} ({})", p.kind, p.format, p.width, p.height, p.duration, path.display())).into());
            }
            if let Some(f) = preview_after(&snap, p) {
                drop_it().await;
                return Err(f.into());
            }
        }

        // 入库
        let asset_id = self.ingest_probed(&snap, path, media.clone()).await?;
        let local_thumb = self.lib.get(asset_id).ok().flatten().and_then(|a| a.thumb).map(|t| t.display().to_string());
        h.update(|j| {
            j.path = Some(path.to_path_buf());
            j.asset_id = Some(asset_id);
            // 直链和 M3U8 没有网站封面，用入库时截的那一帧
            if j.thumb.is_none() {
                j.thumb = local_thumb;
            }
        });
        Ok((asset_id, media))
    }

    /// 对象存储：下完、入了库的文件在「完成」之前传上去、删掉本地的（`storage/`）。传的时候任务是「处理中」，进度写在 `merge` 里，
    /// 任务还算在忙（按用量计费的平台不会在这时让实例睡）。传不成不算下载失败：文件留在本地，任务照样完成，后台隔几分钟再传。
    /// 本地卷什么都不做
    async fn stash_for_job(&self, h: &JobHandle, asset_id: i64) {
        let Some(info) = self.storage.info() else { return };
        h.update(|j| {
            j.phase = Phase::Post;
            j.merge = 0.0;
            j.storing = true;
            j.log(tr!("正在传到对象存储（{provider}）", provider = info.provider));
        });
        let (h2, last) = (h.clone(), Arc::new(AtomicU64::new(0)));
        let on: crate::storage::Progress = Arc::new(move |sent, total| {
            let pct = if total == 0 { 100 } else { sent * 100 / total };
            // 整百分点变了才通知界面
            if last.swap(pct, Ordering::SeqCst) != pct {
                h2.update(|j| j.merge = pct as f64);
            }
        });
        let r = self.stash(asset_id, Some(on)).await;
        h.update(|j| {
            j.storing = false;
            match &r {
                Ok(true) => {
                    j.merge = 100.0;
                    j.log(tr!("已经传到对象存储"));
                }
                Ok(false) => {}
                Err(e) => j.warn(tr!("这次没传到对象存储，文件先留在服务器的临时盘上，过几分钟自动再传：{err}", err = e)),
            }
        });
        if let Err(e) = r {
            tracing::error!("任务 {} 下完的文件没传到对象存储：{e:#}", h.id);
        }
    }

    /// 任务完成：记下完成时间，通知界面（下载完成的提示、素材库刷新）。录直播的写上录了多久；
    /// 录制被中断、这次打开才整理好的，另外提示一次放在哪
    fn finish_done(&self, h: &JobHandle, path: &Path, asset_id: i64, media: Option<&crate::ffmpeg::Probe>) {
        let dir = self.paths.human_dir(path);
        // 手机上没有「影片 › Captae」这种文件夹（下完的进 App 的素材库，存相册是 App 的事）：不写位置，只说进了素材库。
        // Rust 这边分不出 iPhone 和 iPad，所以不写设备名
        let phone = self.runner.kind() != "desktop";
        let secs = media.and_then(|m| m.duration);
        // 只认文件（图集传进来的是文件夹，大小在 run_gallery 里按整个文件夹算好了）
        // 对象存储下本地那一份这时已经传上去删掉了：看那边记的大小
        let bytes = self.file_len(path).unwrap_or(0);
        let mut interrupted = false;
        h.update(|j| {
            j.state = JobState::Done;
            j.phase = Phase::Done;
            j.after_verify = false;
            j.boost = false;
            j.speed = 0.0;
            j.got = j.size.max(j.got);
            // 写真实的文件大小：下载中的预估只增不减（不让进度条倒退），YouTube 分段下载时 yt-dlp 中途的预估常常偏大好几倍，
            // 原来一直留在「已完成」那一行和详情里（0.5.0 发版前 Devin macOS R2：写 743 MB，文件 173 MB；0.4.0 就这样）
            if bytes > 0 && j.rec.is_none() {
                j.size = mb(bytes as f64);
                j.got = j.size;
            }
            j.when = Some(tr!("刚刚"));
            j.done_at = Some(now_ms());
            match j.rec.as_mut() {
                Some(r) => {
                    r.until.get_or_insert(now_ms());
                    r.stopping = false;
                    r.secs = secs;
                    interrupted = r.interrupted;
                    if bytes > 0 {
                        j.size = mb(bytes as f64);
                        j.got = j.size;
                    }
                    if let Some(s) = secs {
                        j.dur = clock(s);
                    }
                    // 没读到时长时原来写「一段」：各自是一整句，不拼片段
                    j.log(match (interrupted, secs) {
                        _ if phone => match (interrupted, secs) {
                            (true, Some(s)) => tr!("录制被中断（Captae 退出时还在录），录到的 {dur} 已经整理好，存进了素材库", dur = long_dur(s)),
                            (true, None) => tr!("录制被中断（Captae 退出时还在录），录到的 一段 已经整理好，存进了素材库"),
                            (false, Some(s)) => tr!("录了 {dur}，已存进素材库", dur = long_dur(s)),
                            (false, None) => tr!("录了 一段，已存进素材库"),
                        },
                        (true, Some(s)) => tr!("录制被中断（Captae 退出时还在录），录到的 {dur} 已经整理好，保存到 {dir}", dur = long_dur(s), dir = dir),
                        (true, None) => tr!("录制被中断（Captae 退出时还在录），录到的 一段 已经整理好，保存到 {dir}", dir = dir),
                        (false, Some(s)) => tr!("录了 {dur}，已保存到 {dir}", dur = long_dur(s), dir = dir),
                        (false, None) => tr!("录了 一段，已保存到 {dir}", dir = dir),
                    });
                }
                None if phone => j.log(tr!("完成，已存进素材库")),
                None => j.log(tr!("完成，已保存到 {dir}", dir = dir)),
            }
        });
        let title = h.snapshot().title;
        if interrupted {
            self.emit(Event::Notice {
                key: format!("rec_interrupted_{}", h.id),
                title: tr!("上次退出时还在录的直播已经保存好了"),
                text: match secs {
                    Some(s) if phone => tr!("「{title}」录到的 {dur} 整理好了，在素材库里", title = title, dur = long_dur(s)),
                    None if phone => tr!("「{title}」录到的 一段 整理好了，在素材库里", title = title),
                    Some(s) => tr!("「{title}」录到的 {dur} 整理好了，放在 {dir}，素材库里也有", title = title, dur = long_dur(s), dir = dir),
                    None => tr!("「{title}」录到的 一段 整理好了，放在 {dir}，素材库里也有", title = title, dir = dir),
                },
            });
        }
        self.emit(Event::Finished { id: h.id, title, path: path.to_path_buf(), asset_id: Some(asset_id) });
        self.emit(Event::Library);
    }

    /// Captae 上次在录直播时退出了（或者崩溃、被强制结束）：不重新录，把录到的部分整理成能播放的文件，放进保存位置和素材库，
    /// 任务记成完成、写明「录制被中断」。录制时写的都是 MPEG-TS、没有文件头的音频流这类边写边能读的格式，进程被直接结束也只丢最后一点
    async fn recover_recording(&self, h: &JobHandle, ctx: &Ctx) -> Result<()> {
        let job = h.snapshot();
        let rec = job.rec.clone().unwrap_or_default();
        let raw = rec.raw.clone().filter(|p| p.exists()).ok_or_else(|| anyhow!(tr!("录制被中断了，录到的部分没有找到（可能已经被删掉了）")))?;
        let out_dir = rec.out.clone().unwrap_or_else(|| self.paths.dir_for_kind(if job.audio { "audio" } else { "video" }).to_path_buf());
        let stem = if job.untitled { tr!("直播录像") } else { job.title.trim_end_matches(".m3u8").to_string() };
        let path = if raw.is_dir() {
            // M3U8 引擎录的（画面一路、可能还有单独一路声音），或者 yt-dlp 的中间目录（里面最大的那个就是录到的）
            let (v, a) = hls::recorded_tracks(&raw);
            let (v, a) = match v {
                Some(v) => (v, a),
                None => (crate::engine::largest_file(&raw).ok_or_else(|| anyhow!(tr!("录制被中断了，还没有录到内容")))?, None),
            };
            let p = crate::ffmpeg::tidy_recording(&ctx.tools, &v, a.as_deref(), &out_dir, &stem).await?;
            let _ = tokio::fs::remove_dir_all(&raw).await;
            if let Some(parent) = raw.parent().filter(|p| p.ends_with(".captae-tmp")) {
                let _ = tokio::fs::remove_dir(parent).await;
            }
            p
        } else {
            // 电台流：aria2 直接写在保存位置的那个文件
            let _ = tokio::fs::remove_file(format!("{}.aria2", raw.display())).await;
            aria2::tidy_stream(&ctx.tools, &raw).await?
        };
        let (asset_id, media) = self.check_and_ingest(h, &ctx.tools, &path, true).await?;
        self.stash_for_job(h, asset_id).await;
        self.finish_done(h, &path, asset_id, media.as_ref());
        Ok(())
    }

    /// 文件入库：ffprobe 取技术参数，生成缩略图，写入元数据。
    pub async fn ingest(&self, job: &Job, path: &Path) -> Result<i64> {
        let probe = crate::ffmpeg::probe(&self.toolbox(), path).await.ok();
        self.ingest_probed(job, path, probe).await
    }

    async fn ingest_probed(&self, job: &Job, path: &Path, probe: Option<crate::ffmpeg::Probe>) -> Result<i64> {
        let tools = self.toolbox();
        // 没有 ffprobe（手机上）：MP4 / M4A 自己读 moov，素材库里照样有类型、宽高、时长；格式按扩展名
        let no_ffprobe = !tools.has(crate::tools::Tool::Ffprobe);
        let probe = probe.or_else(|| no_ffprobe.then(|| crate::engine::remux::mp4_info(path)).flatten()).unwrap_or_default();
        let meta = job.meta.clone().unwrap_or_default();
        let kind = if probe.kind.is_empty() { detect::media_kind_of_ext(&path.extension().unwrap_or_default().to_string_lossy()).to_string() } else { probe.kind.clone() };
        let thumb = if kind == "video" || kind == "image" {
            let t = self.paths.thumbs.join(format!("{}.jpg", crate::util::stamp()));
            crate::ffmpeg::thumbnail(&tools, path, &kind, probe.duration, &t).await.ok().map(|_| t)
        } else {
            None
        };
        let size = tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0);
        let site = site_label(&job.url, job.req.page_url.as_deref(), meta.extractor.as_deref());
        let title = if job.untitled { path.file_stem().unwrap_or_default().to_string_lossy().to_string() } else { job.title.clone() };
        // 只下了一段：素材库里的标题带上时间段，和整个下载的那一条分得开
        let title = match (&job.section, job.untitled) {
            (Some(sec), false) => format!("{title} {}", sec.label()),
            _ => title,
        };
        let a = NewAsset {
            kind,
            title,
            description: meta.description.clone().unwrap_or_default().chars().take(4000).collect(),
            source_url: job.url.clone(),
            page_url: job.req.page_url.clone().or(meta.webpage_url.clone()).unwrap_or_default(),
            site,
            uploader: meta.uploader.clone().unwrap_or_default(),
            path: path.to_path_buf(),
            format: if probe.format.is_empty() && no_ffprobe { path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default() } else { probe.format.clone() },
            width: probe.width.or(meta.width),
            height: probe.height.or(meta.height),
            duration: probe.duration.or(meta.duration),
            size,
            thumb,
            tags: vec![],
            parent_id: None,
            // 录直播录下来的：插件、AI 助手按链接查「下载过没有」时不算（同一个直播链接下次录的是别的内容）
            live: job.rec.is_some(),
            // 只下了一段：同样不算这个链接「下载过了」
            clip: job.section.is_some(),
        };
        let id = self.lib.add(&a)?;
        // 素材库整理过、开着自动归类时，后台往已有的分类里放（不挡下载完成）
        crate::categorize::on_added(self, id);
        Ok(id)
    }

    /// 把本地已有文件加入素材库（转换、剪辑的产物也走这里）。
    pub async fn import_file(&self, path: &Path, parent: Option<i64>, title: Option<String>) -> Result<i64> {
        self.import_file_with(path, parent, title, true).await
    }

    /// categorize：放进来以后按「新下载的自动放进分类」走一遍（拖进窗口的一批不走，见 import_paths）
    async fn import_file_with(&self, path: &Path, parent: Option<i64>, title: Option<String>, categorize: bool) -> Result<i64> {
        let tools = self.toolbox();
        let probe = crate::ffmpeg::probe(&tools, path).await?;
        let parent_asset = parent.and_then(|p| self.lib.get(p).ok().flatten());
        let parent_dur = parent_asset.as_ref().and_then(|p| p.duration);
        let thumb = if probe.kind == "video" || probe.kind == "image" {
            let t = self.paths.thumbs.join(format!("{}.jpg", crate::util::stamp()));
            crate::ffmpeg::thumbnail(&tools, path, &probe.kind, probe.duration, &t).await.ok().map(|_| t)
        } else {
            None
        };
        let a = NewAsset {
            kind: probe.kind.clone(),
            title: title.unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().to_string()),
            description: parent_asset.as_ref().map(|p| p.desc.clone()).unwrap_or_default(),
            source_url: parent_asset.as_ref().map(|p| p.url.clone()).unwrap_or_default(),
            page_url: parent_asset.as_ref().map(|p| p.page.clone()).unwrap_or_default(),
            site: parent_asset.as_ref().map(|p| p.src.clone()).unwrap_or_else(|| "本地".into()),
            uploader: parent_asset.as_ref().map(|p| p.uploader.clone()).unwrap_or_default(),
            path: path.to_path_buf(),
            format: probe.format.clone(),
            width: probe.width,
            height: probe.height,
            duration: probe.duration,
            size: probe.size.max(tokio::fs::metadata(path).await.map(|m| m.len()).unwrap_or(0)),
            thumb,
            // 直播录像转换、剪辑出来的也带着同一个来源链接：一样不算「下载过了」
            live: parent_asset.as_ref().is_some_and(|p| p.live),
            clip: parent_asset.as_ref().is_some_and(|p| p.clip),
            tags: parent_asset.map(|p| p.tags).unwrap_or_default(),
            parent_id: parent,
        };
        let id = self.lib.add(&a)?;
        // 去掉过赞助片段的视频转成别的格式：还是一样长，网站字幕照样要对时间
        if let Some(c) = parent.and_then(|p| crate::sponsor::of(self, p)).filter(|_| matches!((parent_dur, probe.duration), (Some(x), Some(y)) if (x - y).abs() < 1.5)) {
            crate::sponsor::remember(self, id, Some(&c));
        }
        // 转换、剪辑出来的跟着原素材的分类；导入的本地文件照新下载的办（拖进窗口的一批除外）
        if categorize {
            crate::categorize::on_added(self, id);
        }
        self.emit(Event::Library);
        // 对象存储：转换、剪辑的产物、上传的文件入库以后放到后台去传（本地卷什么都不做）
        self.stash_later(id);
        Ok(id)
    }

    /// 把拖进窗口的一批文件、文件夹放进素材库（2026-11-30，参考 sdown）。文件留在原来的位置（素材库记它的路径，和 import_file 一样，不复制一份）。
    /// - 文件夹往下找，按扩展名只要视频、声音、图片；往下找时跳过「.」开头的、符号链接和 macOS 的包（照片图库这类），最多看 IMPORT_SCAN_MAX 项、IMPORT_DEPTH 层。
    ///   直接拖进来的那几项照用（是符号链接就跟过去，「.」开头的也要）。
    /// - 同一个路径已经在库里的算 existed，不占名额；新文件一次最多 IMPORT_MAX 个，多出来的不放，more = true。
    /// - 读不了的文件（ffprobe 报错）算 skipped，打不开的文件夹算 unreadable。没有 ffprobe 时直接报错，不把每个文件都说成「不是媒体」。
    /// - 不自动归类（`import_file` 会按「新下载的自动放进分类」去问 AI 模型：拖进来几百张照片就是几百次请求，可能把照片的封面发出去），要分类的用「用 AI 整理」。
    /// - 同一时间只跑一批（连着拖两次时第二批等第一批做完，看得到第一批放进去的，不重复处理）。几个文件一个一个来（ffprobe、截封面）
    pub async fn import_paths(&self, paths: &[PathBuf], on: impl FnMut(usize, usize)) -> Result<ImportReport> {
        self.import_paths_max(paths, IMPORT_MAX, on).await
    }

    async fn import_paths_max(&self, paths: &[PathBuf], max: usize, mut on: impl FnMut(usize, usize)) -> Result<ImportReport> {
        static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = ONE_AT_A_TIME.lock().await;
        if !self.toolbox().has(crate::tools::Tool::Ffprobe) {
            bail!(tr!("找不到 ffprobe，没法读文件信息。重新安装 Captae 可以修好"));
        }
        let mut r = ImportReport::default();
        let mut files: Vec<PathBuf> = vec![];
        let mut seen = 0usize;
        // (路径, 深度, 是不是直接拖进来的)
        let mut stack: Vec<(PathBuf, usize, bool)> = paths.iter().rev().map(|p| (p.clone(), 0, true)).collect();
        while let Some((p, depth, top)) = stack.pop() {
            seen += 1;
            if files.len() >= max || seen > IMPORT_SCAN_MAX {
                r.more = true;
                break;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let meta = if top { tokio::fs::metadata(&p).await } else { tokio::fs::symlink_metadata(&p).await };
            let Ok(meta) = meta else {
                r.skipped += 1;
                continue;
            };
            if !top && (name.starts_with('.') || meta.file_type().is_symlink()) {
                continue;
            }
            if meta.is_dir() {
                if (!top && is_package_dir(name)) || depth >= IMPORT_DEPTH {
                    continue;
                }
                match tokio::fs::read_dir(&p).await {
                    Ok(mut rd) => {
                        let mut kids = vec![];
                        while let Ok(Some(e)) = rd.next_entry().await {
                            kids.push(e.path());
                        }
                        kids.sort();
                        stack.extend(kids.into_iter().rev().map(|k| (k, depth + 1, false)));
                    }
                    Err(e) => {
                        tracing::info!("拖进来的文件夹打不开：{}：{e}", p.display());
                        r.unreadable += 1;
                    }
                }
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(crate::detect::media_kind_of_ext(ext), "video" | "audio" | "image") {
                r.skipped += 1;
            } else if let Ok(Some(a)) = self.lib.by_path(&p) {
                r.existed.push(a.id);
            } else {
                files.push(p);
            }
        }
        let n = files.len();
        for (k, f) in files.into_iter().enumerate() {
            on(k, n);
            match self.import_file_with(&f, None, None, false).await {
                Ok(id) => r.added.push(id),
                Err(e) => {
                    tracing::info!("拖进来的文件没放进素材库：{}：{e:#}", f.display());
                    r.skipped += 1;
                }
            }
        }
        on(n, n);
        Ok(r)
    }

    // ------------------------------------------------------------------ 登录（第二阶段）

    /// 桌面端启动时接上登录窗口的存储
    pub fn set_login_store(&self, s: Arc<dyn login::Store>) {
        *self.login_store.write().unwrap() = Some(s);
    }

    /// 在 Captae 里登录过 / 验证过的网站
    pub fn logins(&self) -> login::Logins {
        self.logins.lock().unwrap().clone()
    }

    /// 记下：这个网站在 Captae 里登录了 / 验证过了（只记网站和时间）
    pub fn login_mark(&self, key: &str, how: login::How, at: Option<i64>) {
        let mut l = self.logins.lock().unwrap();
        l.mark(key, how, at);
        let _ = self.state.save_logins(&self.lib, &self.paths, &l);
    }

    /// 忘掉这个网站（退出、清除验证以后）
    pub fn login_forget(&self, key: &str) -> bool {
        let mut l = self.logins.lock().unwrap();
        let gone = l.forget(key);
        if gone {
            let _ = self.state.save_logins(&self.lib, &self.paths, &l);
        }
        gone
    }

    /// 在等这个网站登录 / 验证的任务：失败了、错误码是 need_login / need_verify、链接或来源页面属于这个网站
    pub fn login_waiting(&self, key: &str) -> Vec<JobId> {
        use crate::errors::ErrorCode::{NeedLogin, NeedVerify};
        self.jobs()
            .into_iter()
            .filter(|j| j.state == JobState::Failed && j.fail.as_ref().is_some_and(|f| matches!(f.code, NeedLogin | NeedVerify)))
            .filter(|j| login::url_in_key(&j.url, key) || j.req.page_url.as_deref().is_some_and(|p| login::url_in_key(p, key)))
            .map(|j| j.id)
            .collect()
    }

    /// 登录好了 / 验证完了：这些任务带上登录状态重试（YouTube 也带）。返回重试了几个
    pub fn login_retry(&self, ids: &[JobId]) -> usize {
        let mut n = 0;
        for &id in ids {
            if self.job(id).is_some_and(|j| j.state == JobState::Failed) {
                self.handle(id).update(|j| {
                    j.needs_login = true;
                    j.after_verify = true;
                });
                if self.act(id, JobAction::Retry).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    /// 这个任务这次要带的登录状态（规则见 `login::plan`）。`needed`：报过要登录 / 要验证（YouTube 只有这时才带）
    pub async fn auth_for(&self, job: &Job, needed: bool) -> login::Auth {
        self.auth_for_url(&job.url, &job.req, job.eng == Engine::YtDlp, needed).await
    }

    /// 按链接算这次带哪份登录状态（`auth_for` 的本体；订阅读列表时没有任务，也用它）。ytdlp：交给 yt-dlp（只有它会读浏览器）
    pub async fn auth_for_url(&self, url: &str, req: &AddRequest, ytdlp: bool, needed: bool) -> login::Auth {
        let browser = self.settings().cookies_from_browser;
        let plan = {
            let l = self.logins.lock().unwrap();
            login::plan(url, req.page_url.as_deref(), !req.cookies.is_empty(), needed, &l, &browser)
        };
        let dir = login::auth_dir(&self.paths);
        let tools = self.toolbox();
        match plan {
            login::Plan::None => login::Auth::default(),
            login::Plan::Extension => login::extension_auth(req.cookies.clone(), req.user_agent.clone(), &tools, dir).await,
            login::Plan::Store(key) => {
                let store = self.login_store.read().unwrap().clone();
                let Some(store) = store else { return login::Auth::default() };
                let how = self.logins.lock().unwrap().get(&key).map(|r| r.how).unwrap_or(login::How::Login);
                match store.cookies(login::key_domains(&key)).await {
                    Ok(c) if !c.is_empty() => login::store_auth(&key, how, c, &tools, dir).await,
                    Ok(_) => login::Auth::default(),
                    Err(e) => {
                        tracing::warn!("读登录存储失败：{e:#}");
                        login::Auth::default()
                    }
                }
            }
            // 读浏览器只有 yt-dlp 会：直链、M3U8 用不上
            login::Plan::Browser(b) if ytdlp => {
                login::Auth { browser: Some(b.into()), from: tr!("{browser} 里的登录状态", browser = login::browser_name(b)), dir, ..Default::default() }
            }
            login::Plan::Browser(_) => login::Auth::default(),
        }
    }

    /// 任务记录里写一句这次带了哪份登录状态（不写值）；第一次用 YouTube 账号时提示一次
    fn note_auth(&self, h: &JobHandle, auth: &login::Auth, job: &Job) {
        if auth.is_empty() {
            return;
        }
        let from = auth.from.clone();
        h.update(|j| j.log(tr!("带上了登录状态：{from}", from = from)));
        let youtube = login::is_youtube(&job.url) || job.req.page_url.as_deref().is_some_and(login::is_youtube);
        if !youtube {
            return;
        }
        let first = {
            let mut l = self.logins.lock().unwrap();
            let first = l.tell_once("youtube");
            if first {
                let _ = self.state.save_logins(&self.lib, &self.paths, &l);
            }
            first
        };
        if first {
            self.emit(Event::Notice {
                key: "youtube_login".into(),
                title: tr!("这次带上了你的 YouTube 登录状态"),
                text: tr!("这个视频要登录才能看。只有遇到年龄限制、会员视频、要确认不是机器人时才带；用账号大量下载，账号可能被 YouTube 限制。"),
            });
        }
    }

    // ------------------------------------------------------------------ 预设

    pub fn presets(&self) -> Vec<Preset> {
        self.presets.read().unwrap().clone()
    }
    pub fn preset(&self, name: &str) -> Option<Preset> {
        self.presets.read().unwrap().iter().find(|p| p.name == name).cloned()
    }
    pub fn set_presets(&self, v: Vec<Preset>) -> Result<()> {
        self.state.save_presets(&self.lib, &self.paths, &v)?;
        *self.presets.write().unwrap() = v;
        Ok(())
    }

    // ------------------------------------------------------------------ 嗅探

    pub fn push_sniffed(&self, s: Sniffed) {
        let mut v = self.sniffed.lock().unwrap();
        v.retain(|x| x.url != s.url);
        v.insert(0, s.clone());
        v.truncate(50);
        drop(v);
        self.emit(Event::Sniffed { item: s });
    }
    pub fn sniffed(&self) -> Vec<Sniffed> {
        self.sniffed.lock().unwrap().clone()
    }
    pub fn take_sniffed(&self, url: &str) -> Option<Sniffed> {
        let mut v = self.sniffed.lock().unwrap();
        let i = v.iter().position(|s| s.url == url)?;
        Some(v.remove(i))
    }

    // ------------------------------------------------------------------ 持久化

    /// 只存未完成任务的请求，重启后恢复成暂停状态，不自动开跑。
    fn persist_queue(&self) {
        if !self.owns_queue || self.restoring.load(Ordering::SeqCst) {
            return;
        }
        let jobs = self.jobs();
        let held = self.held.lock().unwrap().clone();
        // 未完成的全部保留；已完成的只留最近 30 个，让「已完成」页签重开后不是空的
        let done: Vec<_> = jobs.iter().filter(|j| j.state == JobState::Done).rev().take(30).collect();
        let v: Vec<serde_json::Value> = jobs
            .iter()
            .filter(|j| j.state.is_active() || j.state == JobState::Failed)
            .chain(done.into_iter().rev())
            // 登录状态（插件带来的 cookies、Cookie 请求头）不写进 queue.json
            .map(|j| {
                let mut x = serde_json::json!({"req": j.req.without_secrets(), "title": j.title, "pri": j.pri, "err": j.err, "job": j});
                if held.contains(&j.id) {
                    x["held"] = true.into();
                }
                x
            })
            .collect();
        if let Err(e) = self.state.save_queue(&self.lib, &self.paths, &serde_json::to_vec(&v).unwrap_or_default()) {
            tracing::warn!("队列没存下来：{e:#}");
        }
    }

    /// 恢复上次的队列。每一条先 `add` 再改回原来的状态：`add` 放进去时是「排队 / 读取」，
    /// 这期间不能写盘，不然最后恢复的那一条（最新完成的）会以「排队」留在 queue.json 里，下次打开又下一遍。
    /// 所以恢复期间 `persist_queue` 不写，全部恢复完再写一次（恢复到一半崩了，原来的 queue.json 也还在）。
    /// 调度器在这之后才启动（open_with），恢复期间没有任务会被开始
    fn restore_queue(&self) {
        self.restoring.store(true, Ordering::SeqCst);
        self.restore_queue_inner();
        self.restoring.store(false, Ordering::SeqCst);
        self.persist_queue();
    }

    fn restore_queue_inner(&self) {
        let Some(b) = self.state.queue(&self.lib, &self.paths) else { return };
        let Ok(v) = serde_json::from_slice::<Vec<serde_json::Value>>(&b) else { return };
        for x in v {
            let Ok(mut req) = serde_json::from_value::<AddRequest>(x["req"].clone()) else { continue };
            // 恢复出来的不插队（`add` 里带这个标记的按顺序排）。只在加的这一下借用它，加完放回原来的值：它同时是「地址是网页给的」的记号
            // （`AddRequest::from_web`），留着的话主人自己加的内网地址（家里 NAS 上的直链）重开以后一律被拦，接着下不了
            let sniffed = req.from_sniff;
            req.from_sniff = true;
            // 时间段过不了核对（旧版本存下的、或者改过规则）时去掉时间段再加，不把整条任务丢掉
            let added = match self.add(req.clone()) {
                Err(_) if req.section.is_some() => self.add(AddRequest { section: None, ..req }),
                r => r,
            };
            if let Ok(j) = added {
                let title = x["title"].as_str().map(str::to_string);
                let saved = &x["job"];
                // 点「重新打开」装更新之前停下来的（hold_for_update）：恢复成暂停，但不写「点继续接着下」，桌面端确认更新过以后马上接着下
                // （记录里接着就是「继续」，写了反倒前后矛盾）；没接着下的由 release_held 补上这一句
                let held = x["held"].as_bool() == Some(true);
                let st = saved["state"].as_str().unwrap_or("");
                self.handle(j.id).update(|j| {
                    j.req.from_sniff = sniffed;
                    j.boost = false;
                    if let Some(t) = title {
                        j.untitled = saved["untitled"].as_bool().unwrap_or_else(|| t.contains("正在读取"));
                        j.title = t;
                    }
                    // 下载记录原样放回去（暂停的任务也保留之前的记录）
                    let saved_log: Vec<crate::model::LogLine> = saved["log"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|l| {
                                    let lv = match l[2].as_str() {
                                        Some("warn") => "warn",
                                        Some("err") => "err",
                                        _ => "",
                                    };
                                    crate::model::LogLine(l[0].as_i64().unwrap_or(0), l[1].as_str().unwrap_or("").to_string(), lv)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !saved_log.is_empty() {
                        j.log = saved_log;
                    }
                    if st == "done" || st == "failed" {
                        // 结束了的任务只是展示，原样放回去
                        let s = |k: &str| saved[k].as_str().map(str::to_string);
                        j.state = if st == "done" { JobState::Done } else { JobState::Failed };
                        j.phase = serde_json::from_value(saved["phase"].clone()).unwrap_or(Phase::Done);
                        j.size = saved["size"].as_f64().unwrap_or(0.0);
                        j.got = saved["got"].as_f64().unwrap_or(0.0);
                        j.fmt = s("fmt").unwrap_or_default();
                        j.dur = s("dur").unwrap_or_default();
                        j.thumb = s("thumb");
                        j.when = s("when");
                        j.err = s("err");
                        j.audio = saved["audio"].as_bool().unwrap_or(false);
                        j.path = s("path").map(PathBuf::from);
                        j.asset_id = saved["assetId"].as_i64();
                        j.done_at = saved["doneAt"].as_i64();
                        j.fail = serde_json::from_value(saved["fail"].clone()).ok();
                        j.needs_login = j.fail.as_ref().is_some_and(|f: &crate::errors::Failure| matches!(f.code, crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::NeedVerify));
                        j.retry_at = saved["retryAt"].as_i64();
                        j.playlist = serde_json::from_value(saved["playlist"].clone()).ok();
                        j.gallery = serde_json::from_value(saved["gallery"].clone()).ok();
                        j.sponsor = serde_json::from_value(saved["sponsor"].clone()).ok();
                    } else if let Some(rec) = serde_json::from_value::<Rec>(saved["rec"].clone()).ok().filter(|r| r.raw.is_some()) {
                        // 退出时还在录直播（或者正在保存录到的部分）：这次不重新录，开始以后把录到的部分整理好（recover_recording）
                        let raw = rec.raw.clone().unwrap_or_default();
                        let until = last_write(&raw).unwrap_or_else(now_ms);
                        j.state = JobState::Queue;
                        j.phase = Phase::Merge;
                        j.live = true;
                        j.fmt = saved["fmt"].as_str().unwrap_or_default().to_string();
                        j.thumb = saved["thumb"].as_str().map(str::to_string);
                        j.got = saved["got"].as_f64().unwrap_or(0.0);
                        j.rec = Some(Rec { until: Some(rec.until.unwrap_or(until)), stopping: true, interrupted: true, ..rec });
                        j.log(tr!("Captae 上次退出时还在录这个直播，正在把录到的部分整理好"));
                    } else if saved["choose"].as_bool() == Some(true) {
                        // 播放列表还在等选条目：原样放回去，不重新读取
                        j.state = JobState::Pause;
                        j.phase = Phase::Probe;
                        j.choose = true;
                        j.entries = serde_json::from_value(saved["entries"].clone()).unwrap_or_default();
                        j.thumb = saved["thumb"].as_str().map(str::to_string);
                        j.list_kind = saved["listKind"].as_str().map(str::to_string);
                    } else if saved["askDir"].as_bool() == Some(true) && j.out_dir.is_none() {
                        // 退出时还没选存到哪：照旧停着，等用户点「选位置」，不一打开就弹窗口
                        j.state = JobState::Pause;
                        j.ask_dir = true;
                    } else if st != "pause" && saved["phase"].as_str().unwrap_or("probe") == "probe" {
                        // 退出时还在读取视频信息：重新排队，自动再读一次，不留在暂停状态。
                        // 暂停着的不算：恢复出来的暂停任务 phase 还是 probe，不看 state 的话再重开一次它就自己开始下了
                        j.state = JobState::Queue;
                        j.log(tr!("Captae 重新打开，接着读取视频信息"));
                    } else {
                        j.state = JobState::Pause;
                        // 直链下到一半的文件（aria2 直接写在保存位置）：记回来，继续时接着下，取消时才知道删哪个
                        // （已下载多少不记回来：只在存盘那一刻记过，不准）
                        j.path = saved["path"].as_str().map(PathBuf::from).filter(|p| p.exists());
                        // 已经进了素材库的（退出时正在执行预设里下载之后的步骤）也记回来：取消时靠它知道 path 是素材、不能删（cleanup_partial）
                        j.asset_id = saved["assetId"].as_i64();
                        if !held {
                            j.log(tr!("Captae 重新打开，任务已恢复，点继续接着下"));
                        }
                    }
                });
                // 记号跟着新编号走（任务号每次打开都重新排）
                if held && self.job(j.id).is_some_and(|j| j.state == JobState::Pause) {
                    self.held.lock().unwrap().insert(j.id);
                    self.restored.lock().unwrap().insert(j.id);
                }
            }
        }
    }
}

/// yt-dlp 这次下载会不会让 ffmpeg 自己去读网络地址（是的话返回这一步叫什么）：
/// 只下一段（`--download-sections` 由 ffmpeg 下）；录直播、而且这一路是 M3U8 / RTMP 这类（yt-dlp 自己的 M3U8 下载器不录直播，交给 ffmpeg）。
/// `protocol` 是读取信息时 yt-dlp 给的（`m3u8_native`、`https`、`http_dash_segments`……），读不到按会用 ffmpeg 算
fn ytdlp_ffmpeg_step(live: bool, section: bool, protocol: Option<&str>) -> Option<String> {
    if section {
        return Some(tr!("只下一段"));
    }
    let by_ffmpeg = protocol.is_none_or(|p| ["m3u8", "rtmp", "rtsp", "mms"].iter().any(|x| p.contains(x)));
    (live && by_ffmpeg).then(|| tr!("录这个直播"))
}

/// yt-dlp 读到的信息存在这里，下载时 `--load-info-json` 用。多视频帖子的每个条目各存一份。
pub(crate) fn info_json_path(paths: &Paths, url: &str, item: Option<u32>) -> PathBuf {
    let key = match item {
        Some(n) => crate::util::url_key(&format!("{url}#item={n}")),
        None => crate::util::url_key(url),
    };
    paths.work.join(format!("{key}.info.json"))
}

/// 「12 分 34 秒」「1 小时 5 分」「45 秒」（任务记录里写录了多久）
pub(crate) fn long_dur(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    if s >= 3600 {
        tr!("{h} 小时 {m} 分", h = s / 3600, m = s % 3600 / 60)
    } else if s >= 60 {
        tr!("{m} 分 {s} 秒", m = s / 60, s = s % 60)
    } else {
        tr!("{n} 秒", n = s)
    }
}

/// 录直播最多录多久的说法：整分钟只写分钟（「10 分钟」「3 小时」「1 小时 30 分」），不是整分钟的照 `long_dur`（「45 秒」）
pub(crate) fn limit_label(s: u64) -> String {
    if s < 60 || s % 60 != 0 {
        return long_dur(s as f64);
    }
    let m = s / 60;
    match (m / 60, m % 60) {
        (0, m) => tr!("{n} 分钟", n = m),
        (h, 0) => tr!("{n} 小时", n = h),
        (h, m) => tr!("{h} 小时 {m} 分", h = h, m = m),
    }
}

/// 文件（或目录里的文件）最后一次写入的时刻（毫秒）：录制被中断时，大概就是 Captae 退出的时候
fn last_write(p: &Path) -> Option<i64> {
    let m = std::fs::metadata(p).ok()?;
    let t = if m.is_dir() {
        std::fs::read_dir(p).ok()?.flatten().filter_map(|e| e.metadata().ok()?.modified().ok()).max()?
    } else {
        m.modified().ok()?
    };
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
}

/// 删掉可能还有程序在往里写的目录（取消录直播时 yt-dlp 还没来得及结束）。
/// 直接删的话，清空以后、删目录之前它又建出一个文件，目录就删不掉；先改名，它按原来的路径就建不了新文件了
fn remove_busy_dir(d: &Path) {
    let mut gone = d.as_os_str().to_owned();
    gone.push(".del");
    let gone = PathBuf::from(gone);
    // 上次没删完剩下的（比如删到一半 Captae 退出了）：不先清掉的话改不了名
    let _ = std::fs::remove_dir_all(&gone);
    // 改不了名（Windows 上里面有文件正开着）就按原来的名字删
    let d = if std::fs::rename(d, &gone).is_ok() { gone.as_path() } else { d };
    // 改名那一刻正好在建的文件可能落进来，再删一次就干净了。
    // Windows 上 yt-dlp、ffmpeg 还开着的文件删不掉，等它们退出、放开文件（最多 0.4 秒：取消是在界面线程上做的，不能一直等）
    for i in 0..25 {
        if std::fs::remove_dir_all(d).is_ok() || !d.exists() {
            break;
        }
        if i >= 4 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// 从列表里选了这几个，要不要放进一个用列表名字起名的文件夹（2026-12-30 群里提的）。
/// 不放的：只选了一个；多视频帖子（一条推文里的几个视频，条目没有自己的地址）；AI 助手、命令行指定了保存位置的，就放在它说的地方。
/// 合集里的一条自己又分 P、再选一次时，还放在合集的文件夹里
fn folder_of(list: &Job, picked: &[&Entry]) -> Option<String> {
    if list.req.folder.is_some() {
        return list.req.folder.clone();
    }
    let post = list.list_kind.as_deref().is_none_or(|k| k == "post") && picked.iter().all(|e| e.item.is_some());
    let told = list.req.output_dir.is_some() && list.req.origin.as_deref().is_some_and(|o| o.starts_with("agent:"));
    (picked.len() > 1 && !post && !told).then(|| list.title.clone())
}

/// yt-dlp 这个任务的中间文件目录整个删掉（失败了重试也接不上、或者取消了）
fn remove_tmp(t: &Path) {
    remove_busy_dir(t);
    if let Some(parent) = t.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

/// 下到的不是视频或音频（网页、HTML 当成 .mp4，FIXES 第 8 项）
fn not_media(raw: &str) -> crate::errors::Failure {
    crate::errors::Failure::new(crate::errors::ErrorCode::NoMedia, tr!("下载到的文件不是视频或音频（可能是网页），没有保存"), raw)
}

/// 下到的文件能用：视频、图片要有画面（宽、高都大于 0），声音要有音轨
fn usable(p: &crate::ffmpeg::Probe) -> bool {
    match p.kind.as_str() {
        "video" | "image" => p.width.unwrap_or(0) > 0 && p.height.unwrap_or(0) > 0,
        "audio" => p.has_audio,
        _ => false,
    }
}

/// 下完以后用实际时长核对：比网页上说的短很多，就是只给了试看、试听片段（读取时没认出来的，芒果 TV、网易云 VIP 这类）。
/// 阈值：不到 60%、而且短了 30 秒以上（试看一般只有一两成；留余量给时长写得不准的）。直播回放、录直播、自己加了参数的不核对
fn preview_after(job: &Job, p: &crate::ffmpeg::Probe) -> Option<crate::errors::Failure> {
    // 只下一段的本来就短，不核对
    if job.eng != Engine::YtDlp || job.req.record_live || job.req.section.is_some() || job.req.raw_args.as_ref().is_some_and(|a| !a.is_empty()) {
        return None;
    }
    let meta = job.meta.as_ref()?;
    if meta.live_status.as_deref().is_some_and(|s| s != "not_live") {
        return None;
    }
    // 去掉了赞助片段的：剩下的本来就该短这么多
    let want = meta.duration.filter(|d| *d >= 60.0)? - job.sponsor.map_or(0.0, |s| s.secs);
    let got = p.duration.filter(|d| *d > 0.0)?;
    (got < want * 0.6 && want - got >= 30.0).then(|| ytdlp::preview_failure(&job.url, Some(got), p.kind == "audio", format!("downloaded file is {got:.1}s, the page says {want:.0}s")))
}

/// 在 Captae 里验证完、自动重试又报「要验证」：再去验证也没用（issue #11：小红书验证过了还一直说要验证，验证窗口和 Captae
/// 自己发的请求在网站看来不是同一个浏览器，或者是现在的网络被限制）。改成「网站还是不让读」，不再出「去验证」，原文照留
fn after_verify_failure(after_verify: bool, f: crate::errors::Failure) -> crate::errors::Failure {
    if !after_verify || f.code != crate::errors::ErrorCode::NeedVerify {
        return f;
    }
    let site = f.site.clone().unwrap_or_else(|| tr!("这个网站"));
    let mut g = crate::errors::Failure::new(
        crate::errors::ErrorCode::Blocked,
        tr!("在 Captae 里验证过了，{site}还是不让读：可能是现在的网络被限制了，换个网络或者关掉代理再试；也可以在浏览器里打开这个网页，用插件的下载按钮下载", site = site),
        f.raw.clone(),
    );
    g.site = f.site;
    g
}

/// 任务失败：记下错误码、一句话和原文；网站要求放慢时安排自动重试（15 分钟、45 分钟后各一次）。
pub(crate) fn fail_job(j: &mut Job, mut f: crate::errors::Failure) {
    // 说法里用的网站名字一起交给界面（「登录芒果TV」按钮和上面那句话对得上）；生成说法时没带上的按链接补
    if f.site.is_none() {
        f.site = crate::errors::site_name(&j.url).or_else(|| j.req.page_url.as_deref().and_then(crate::errors::site_name)).map(str::to_string);
    }
    f = after_verify_failure(std::mem::take(&mut j.after_verify), f);
    let msg = f.message.clone();
    j.state = JobState::Failed;
    j.boost = false;
    j.speed = 0.0;
    j.err = Some(msg.clone());
    j.error(tr!("下载没有完成：{reason}", reason = msg));
    if !f.raw.is_empty() && f.raw != msg {
        let raw: String = f.raw.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        j.log(tr!("原始报错：{raw}", raw = raw));
    }
    j.retry_at = None;
    // 要登录 / 要验证：之后重试时 YouTube 也带登录状态
    if matches!(f.code, crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::NeedVerify) {
        j.needs_login = true;
    }
    if f.code == crate::errors::ErrorCode::RateLimited && j.auto_retries < 2 {
        let mins = if j.auto_retries == 0 { 15 } else { 45 };
        j.retry_at = Some(now_ms() + mins * 60_000);
        j.log(tr!("{n} 分钟后自动重试", n = mins));
    }
    j.fail = Some(f);
}

/// 来源站点的展示名：YouTube / 哔哩哔哩 / blender.org …
pub fn site_label(url: &str, page: Option<&str>, extractor: Option<&str>) -> String {
    let pick = page.unwrap_or(url);
    if let Some(d) = detect::detect(pick) {
        if let Some(p) = d.plat {
            return match p {
                "youtube" => "YouTube",
                "bilibili" => "哔哩哔哩",
                "tiktok" => if d.host.contains("douyin") { "抖音" } else { "TikTok" },
                "x" => "X",
                "instagram" => "Instagram",
                "threads" => "Threads",
                _ => p,
            }
            .to_string();
        }
        let parts: Vec<&str> = d.host.split('.').collect();
        if d.host.parse::<std::net::IpAddr>().is_err() && parts.len() >= 2 {
            return parts[parts.len() - 2..].join(".");
        }
        return d.host;
    }
    extractor.unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sites() {
        assert_eq!(site_label("https://www.youtube.com/watch?v=1", None, None), "YouTube");
        assert_eq!(site_label("https://download.blender.org/a.mp4", None, None), "blender.org");
        assert_eq!(site_label("https://cdn.x.com/a.m3u8", Some("https://www.bilibili.com/video/1"), None), "哔哩哔哩");
    }

    /// issue #11：验证完自动重试又报「要验证」：改成网站还是不让读（不再出「去验证」），原文留着，标记用掉就清；别的情况照旧
    #[test]
    fn verify_loop_stops_after_one_verify() {
        use crate::errors::{ErrorCode, Failure};
        let mut f = Failure::new(ErrorCode::NeedVerify, "要验证", "xiaohongshu page: no __INITIAL_STATE__");
        f.site = Some("小红书".into());
        let g = after_verify_failure(true, f.clone());
        assert_eq!(g.code, ErrorCode::Blocked);
        assert!(g.raw.contains("__INITIAL_STATE__") && g.site.as_deref() == Some("小红书") && g.message.contains("小红书"), "{g:?}");
        // 没验证过：照旧是「要验证」
        assert_eq!(after_verify_failure(false, f).code, ErrorCode::NeedVerify);
        // 验证过、但报的是别的错：不改
        assert_eq!(after_verify_failure(true, Failure::new(ErrorCode::Network, "断网", "x")).code, ErrorCode::Network);
    }

    struct FakeStore(Vec<login::Cookie>);
    impl login::Store for FakeStore {
        fn cookies(&self, domains: Vec<String>) -> futures_util::future::BoxFuture<'static, Result<Vec<login::Cookie>>> {
            let v: Vec<login::Cookie> = self.0.iter().filter(|c| domains.iter().any(|d| c.related_to(d))).cloned().collect();
            Box::pin(async move { Ok(v) })
        }
    }

    fn ck(name: &str, value: &str, domain: &str) -> login::Cookie {
        login::Cookie { name: name.into(), value: value.into(), domain: domain.into(), path: "/".into(), secure: true, http_only: true, host_only: false, expires: None }
    }

    /// 拖进来的文件、文件夹放进素材库：只要视频、声音、图片，跳过隐藏的，本来就在的不重复放，读不了的算跳过（本机有 ffmpeg 时才跑）
    #[tokio::test]
    async fn import_dropped_paths() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        let d = dir.path().join("drop");
        std::fs::create_dir_all(d.join("sub/.hidden")).unwrap();
        let mk = |p: std::path::PathBuf, args: &[&str]| {
            let ok = std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(&p).status().unwrap().success();
            assert!(ok);
        };
        mk(d.join("a.mp4"), &["-f", "lavfi", "-i", "color=c=red:s=160x90:d=1", "-pix_fmt", "yuv420p"]);
        mk(d.join("sub/b.mp3"), &["-f", "lavfi", "-i", "sine=d=1"]);
        mk(d.join("sub/c.png"), &["-f", "lavfi", "-i", "color=c=blue:s=64x64", "-frames:v", "1"]);
        mk(d.join("sub/.hidden/h.mp4"), &["-f", "lavfi", "-i", "color=c=red:s=160x90:d=1", "-pix_fmt", "yuv420p"]);
        std::fs::write(d.join("notes.txt"), "x").unwrap();
        std::fs::write(d.join("broken.mp4"), "not a video").unwrap();
        let r = core.import_paths(&[d.clone()], |_, _| {}).await.unwrap();
        assert_eq!((r.added.len(), r.existed.len(), r.skipped, r.more), (3, 0, 2, false), "{r:?}");
        // 再拖一次同一个文件：本来就在，不重复放
        let r2 = core.import_paths(&[d.join("a.mp4")], |_, _| {}).await.unwrap();
        assert_eq!((r2.added.len(), r2.existed.len()), (0, 1));
        assert_eq!(core.lib.count().unwrap(), 3);
        // 文件留在原来的位置
        assert_eq!(core.lib.get(r.added[0]).unwrap().unwrap().path, d.join("a.mp4"));
        // 直接拖进来的「.」开头的文件、符号链接照样要（往下找时才跳过）
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("sub/.hidden/h.mp4"), dir.path().join("link.mp4")).unwrap();
            let r3 = core.import_paths(&[d.join("sub/.hidden/h.mp4")], |_, _| {}).await.unwrap();
            assert_eq!(r3.added.len(), 1, "{r3:?}");
        }
        // 上限只算新放进去的：已经在库里的不占名额，第二次拖同一个文件夹接着放后面的
        let e = dir.path().join("many");
        std::fs::create_dir_all(&e).unwrap();
        for k in 0..3 {
            std::fs::copy(d.join("sub/c.png"), e.join(format!("{k}.png"))).unwrap();
        }
        let mut seen = vec![];
        let r4 = core.import_paths_max(&[e.clone()], 2, |k, n| seen.push((k, n))).await.unwrap();
        assert_eq!((r4.added.len(), r4.more), (2, true), "{r4:?}");
        assert_eq!(seen, vec![(0, 2), (1, 2), (2, 2)]);
        let r5 = core.import_paths_max(&[e.clone()], 2, |_, _| {}).await.unwrap();
        assert_eq!((r5.added.len(), r5.existed.len(), r5.more), (1, 2, false), "{r5:?}");
        // 打不开的文件夹单独算
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = dir.path().join("locked");
            std::fs::create_dir_all(locked.join("in")).unwrap();
            std::fs::set_permissions(locked.join("in"), std::fs::Permissions::from_mode(0o000)).unwrap();
            let r6 = core.import_paths(&[locked.clone()], |_, _| {}).await.unwrap();
            std::fs::set_permissions(locked.join("in"), std::fs::Permissions::from_mode(0o755)).unwrap();
            // root 在 Docker 里照样读得了：那时什么都没有
            assert!(r6.unreadable <= 1 && r6.added.is_empty(), "{r6:?}");
        }
    }

    /// 插件、AI 助手原样转来一段分享文字：Core::add 取出里面那条链接；两条报错
    #[tokio::test]
    async fn add_takes_link_out_of_shared_text() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"})).unwrap();
        // App「分享」复制出来的一段文字（插件、AI 助手原样转来）：取出里面那条链接
        let j = core.add(AddRequest { url: "【开放电影幕后-哔哩哔哩】 https://www.bilibili.com/video/BV121yjzQEWf 看看".into(), ..Default::default() }).unwrap();
        assert_eq!(j.url, "https://www.bilibili.com/video/BV121yjzQEWf");
        core.act(j.id, JobAction::Cancel).ok();
        // 两条链接：不猜，报错
        let e = core.add(AddRequest { url: "https://youtu.be/aaaaaaaaaaa https://youtu.be/bbbbbbbbbbb".into(), ..Default::default() }).unwrap_err().to_string();
        assert!(e.contains('2'), "{e}");
        // 没有链接的文字：照旧说链接不完整
        assert!(core.add(AddRequest { url: "复制打开抖音，看看".into(), ..Default::default() }).is_err());
    }

    /// 什么时候带登录状态（Core 这一层）、queue.json 里没有 cookie、等登录的任务、登录好以后重试
    #[tokio::test]
    async fn login_state_for_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        // 不让测试真的跑 yt-dlp（调度器拿到空档会开始任务）
        core.patch_settings(&serde_json::json!({"ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"})).unwrap();
        core.set_login_store(Arc::new(FakeStore(vec![ck("SESSDATA", "sess-123456", ".bilibili.com"), ck("SAPISID", "yt-123456", ".youtube.com"), ck("SID", "google-123456", ".google.com")])));
        let add = |url: &str| {
            let j = core.add(AddRequest { url: url.into(), ..Default::default() }).unwrap();
            core.act(j.id, JobAction::Pause).unwrap();
            core.job(j.id).unwrap()
        };
        let bili = add("https://www.bilibili.com/video/BV121yjzQEWf");
        assert!(core.auth_for(&bili, false).await.is_empty(), "没在 Captae 里登录过：不带");
        core.login_mark("bilibili", login::How::Login, Some(1));
        let a = core.auth_for(&bili, false).await;
        assert_eq!(a.cookies.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["SESSDATA"]);
        assert!(a.user_agent.as_deref().is_some_and(|u| u.contains("Safari/605.1.15")));
        // YouTube 登录过也不带，报过要登录 / 要验证以后才带；Google 账号本身的 cookie 不带
        let yt = add("https://www.youtube.com/watch?v=mC73amqYFpQ");
        core.login_mark("youtube", login::How::Login, Some(1));
        assert!(core.auth_for(&yt, false).await.is_empty());
        let a = core.auth_for(&yt, true).await;
        assert_eq!(a.cookies.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["SAPISID"]);
        // 第一次用 YouTube 账号：提示一次
        let mut rx = core.subscribe();
        core.note_auth(&core.handle(yt.id), &a, &yt);
        core.note_auth(&core.handle(yt.id), &a, &yt);
        let mut notices = 0;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, Event::Notice { .. }) {
                notices += 1;
            }
        }
        assert_eq!(notices, 1, "只提示一次");
        assert!(core.job(yt.id).unwrap().log.iter().any(|l| l.1.contains("带上了登录状态") && !l.1.contains("yt-123456")));
        // 插件带来的 cookies（和放在请求头里的 Cookie）：给这次下载用，不写进 queue.json
        let chrome_ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
        let ext = core
            .add(AddRequest {
                url: "https://media.example.com/v.m3u8".into(),
                cookies: vec![ck("sid", "ext-secret-1", ".example.com")],
                headers: BTreeMap::from([("Cookie".to_string(), "tok=hdr-secret-2".to_string()), ("Referer".to_string(), "https://example.com/".to_string())]),
                user_agent: Some(chrome_ua.into()),
                origin: Some("extension".into()),
                ..Default::default()
            })
            .unwrap();
        core.act(ext.id, JobAction::Pause).unwrap();
        let ej = core.job(ext.id).unwrap();
        assert!(!ej.req.headers.keys().any(|k| k.eq_ignore_ascii_case("cookie")), "Cookie 请求头不留在请求头里（会进命令行参数）");
        let a = core.auth_for(&ej, false).await;
        assert_eq!(a.cookies.len(), 2);
        assert_eq!(a.user_agent.as_deref(), Some(chrome_ua));
        // 请求头里的 Cookie 只给原来那个主机；插件给的 .example.com 的子域名都给
        assert_eq!(a.jar().header_for("https://media.example.com/seg1.ts").as_deref(), Some("sid=ext-secret-1; tok=hdr-secret-2"));
        assert_eq!(a.jar().header_for("https://cdn.example.com/seg1.ts").as_deref(), Some("sid=ext-secret-1"));
        let q = std::fs::read_to_string(paths.data.join("queue.json")).unwrap();
        assert!(q.contains("media.example.com") && !q.contains("ext-secret-1") && !q.contains("hdr-secret-2"), "{q}");
        // 任务快照（给界面、插件、AI 助手的 JSON）里也没有
        let v = serde_json::to_string(&ej).unwrap();
        assert!(!v.contains("ext-secret-1") && !v.contains("hdr-secret-2"));
        // 等登录的任务：失败了、错误码是 need_login / need_verify、属于这个网站
        core.handle(yt.id).update(|j| fail_job(j, crate::errors::classify("ERROR: [youtube] mC73amqYFpQ: Sign in to confirm your age. This video may be inappropriate for some users.", &j.url)));
        core.handle(bili.id).update(|j| fail_job(j, crate::errors::classify("ERROR: [BiliBili] 1: Unable to download webpage: HTTP Error 500", &j.url)));
        assert_eq!(core.login_waiting("youtube"), vec![yt.id]);
        assert!(core.login_waiting("bilibili").is_empty(), "不是要登录的失败不算");
        assert!(core.job(yt.id).unwrap().needs_login);
        // 登录好了：重试，之后 YouTube 也带
        assert_eq!(core.login_retry(&[yt.id]), 1);
        let j = core.job(yt.id).unwrap();
        assert!(j.state != JobState::Failed && j.needs_login);
        for id in [yt.id, bili.id, ext.id] {
            core.act(id, JobAction::Remove).unwrap();
        }
        // 退出（忘掉这个网站）以后不再带
        assert!(core.login_forget("bilibili"));
        assert!(core.auth_for(&bili, false).await.is_empty());
        assert!(login::Logins::load(&paths.logins()).get("bilibili").is_none());
    }

    /// FIXES 第 7、8 项：入库前的核对
    #[test]
    fn checks_before_ingest() {
        use crate::ffmpeg::Probe;
        // giphy-1d28e6 下到的网页 ffprobe 读不了；Commons 的 .jpg 文件页按扩展名读出 0×0
        assert!(!usable(&Probe { kind: "image".into(), width: Some(0), height: Some(0), ..Default::default() }));
        assert!(!usable(&Probe { kind: "other".into(), ..Default::default() }));
        assert!(usable(&Probe { kind: "image".into(), width: Some(800), height: Some(600), ..Default::default() }));
        assert!(usable(&Probe { kind: "video".into(), width: Some(1280), height: Some(720), duration: Some(10.0), ..Default::default() }));
        assert!(usable(&Probe { kind: "audio".into(), has_audio: true, duration: Some(30.0), ..Default::default() }));
        assert_eq!(not_media("x").code, crate::errors::ErrorCode::NoMedia);
        // mgtv-55e8de：网页说 80 分钟，下到的只有 5 分钟
        let mut j = Job { id: 1, title: "我家那闺女2026".into(), src: String::new(), url: "https://www.mgtv.com/b/899395/24812225.html".into(), plat: None, eng: Engine::YtDlp, fmt: String::new(), dur: String::new(), thumb: None, audio: false, size: 0.0, got: 0.0, speed: 0.0, state: JobState::Run, phase: Phase::Dl, pri: 0, boost: false, err: None, fail: None, choose: false, ask_dir: false, out_dir: None, entries: vec![], playlist: None, retry_at: None, auto_retries: 0, probe_args: vec![], needs_login: false, after_verify: false, live: false, rec: None, when: None, untitled: false, probe_at: None, from: None, done_at: None, log: vec![], segs: vec![], tries: vec![], vars: vec![], v_idx: 0, pick_until: None, merge: 0.0, storing: false, path: None, asset_id: None, tmp: None, section: None, sponsor: None, gallery: None, list_kind: None, req: AddRequest::default(), meta: Some(crate::engine::MediaInfo { duration: Some(4849.0), ..Default::default() }) };
        let got = Probe { kind: "video".into(), width: Some(1280), height: Some(720), duration: Some(300.0), ..Default::default() };
        let f = preview_after(&j, &got).unwrap();
        assert_eq!((f.code, f.message.as_str()), (crate::errors::ErrorCode::NeedLogin, "这是会员内容，没登录只能下到 5 分钟的试看片段，完整版要登录开了会员的芒果TV 账号"));
        // 差不多长的不算；直播回放、录直播不核对
        assert!(preview_after(&j, &Probe { duration: Some(4700.0), ..got.clone() }).is_none());
        j.meta.as_mut().unwrap().live_status = Some("was_live".into());
        assert!(preview_after(&j, &got).is_none());
        j.meta.as_mut().unwrap().live_status = None;
        j.req.record_live = true;
        assert!(preview_after(&j, &got).is_none());
    }

    /// FIXES 第 15 项：暂停一个 yt-dlp 下载，yt-dlp 自己起的子进程（相当于合并用的 ffmpeg）也要结束
    #[tokio::test]
    async fn pause_kills_ytdlp_children() {
        use crate::tools::testkit;
        let dir = tempfile::tempdir().unwrap();
        let pidf = dir.path().join("child.pid");
        let info = r#"{"id":"x","title":"t","duration":100,"ext":"mp4","width":640,"height":360,"formats":[{"format_id":"18","url":"https://example.invalid/x.mp4","ext":"mp4","vcodec":"avc1","acodec":"mp4a","width":640,"height":360}]}"#;
        let fake = testkit::fake(
            dir.path(),
            "yt-dlp",
            &format!("for a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\n{}", testkit::sh_wait_child(&pidf)),
            &format!("if ($args -contains '-J') {{ Write-Output '{info}'; exit 0 }}\n{}", testkit::ps_wait_child(&pidf)),
        );
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none"})).unwrap();
        let j = core.add(AddRequest { url: "https://example.com/watch/1".into(), ..Default::default() }).unwrap();
        let pids = testkit::read_pids(&pidf).await;
        core.act(j.id, JobAction::Pause).unwrap();
        for p in pids {
            assert!(testkit::gone(p).await, "暂停以后 yt-dlp 起的子进程 {p} 还在");
        }
        assert_eq!(core.job(j.id).unwrap().state, JobState::Pause);
    }

    /// FIXES 第 17 项：YouTube 下载时 403（youtube-4c4598 第 2 轮的原文），先换一组客户端重新读、再下一次，还不行才说要验证
    /// 视频号解密：不到 128KB、正好 128KB、更长（后面不动）；已经是明文的不动；解出来不是 MP4 的报错、文件不动
    #[test]
    fn channels_decrypt_file() {
        let dir = tempfile::tempdir().unwrap();
        let plain = |n: usize| -> Vec<u8> {
            let mut v: Vec<u8> = (0..n).map(|i| (i * 13 % 251) as u8).collect();
            v[..12].copy_from_slice(b"\0\0\0\x18ftypisom");
            v
        };
        for n in [100usize, crate::isaac64::ENC_LEN, crate::isaac64::ENC_LEN + 5000] {
            let orig = plain(n);
            let mut enc = orig.clone();
            crate::isaac64::decrypt_prefix(&mut enc, 777);
            let p = dir.path().join(format!("{n}.mp4"));
            std::fs::write(&p, &enc).unwrap();
            assert!(decrypt_file(&p, Some(777)).unwrap(), "{n}");
            assert_eq!(std::fs::read(&p).unwrap(), orig, "{n}");
            // 再来一次：已经是明文，不动
            assert!(!decrypt_file(&p, Some(777)).unwrap());
            assert_eq!(std::fs::read(&p).unwrap(), orig);
        }
        // 种子不对：解出来不是 MP4，报错，文件不动
        let mut enc = plain(4096);
        crate::isaac64::decrypt_prefix(&mut enc, 1);
        let p = dir.path().join("bad.mp4");
        std::fs::write(&p, &enc).unwrap();
        assert!(decrypt_file(&p, Some(2)).is_err());
        assert!(decrypt_file(&p, None).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), enc);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn youtube_403_retries_with_other_clients() {
        let dir = tempfile::tempdir().unwrap();
        let calls = dir.path().join("calls.txt");
        let out = dir.path().join("out");
        let file = out.join("zoo.mp4");
        let fake = dir.path().join("yt-dlp");
        let info = r#"{"id":"jNQXAC9IVRw","title":"Me at the zoo","duration":19,"ext":"mp4","extractor_key":"Youtube","width":320,"height":240,"formats":[{"format_id":"18","url":"https://rr1.googlevideo.com/videoplayback","ext":"mp4","vcodec":"avc1","acodec":"mp4a","width":320,"height":240}]}"#;
        // 假的 yt-dlp：读取照常给信息；下载时没带 player_client 就报 403，带了就「下好」一个文件
        crate::tools::testkit::write_script(
            &fake,
            &format!(
                "#!/bin/sh\necho \"$*\" >> '{c}'\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\ncase \"$*\" in\n  *player_client=*) printf x > '{f}'; echo 'CAPTAE|F|{f}'; exit 0;;\nesac\necho 'ERROR: unable to download video data: HTTP Error 403: Forbidden' >&2\nexit 1\n",
                c = calls.display(),
                f = file.display()
            ),
        );
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none", "ytdlpUseAria2": false})).unwrap();
        let j = core.add(AddRequest { url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        let done = tokio::time::timeout(std::time::Duration::from_secs(30), core.wait(j.id)).await.expect("任务要在 30 秒内结束").unwrap();
        assert_eq!(done.state, JobState::Done, "{:?}", done.fail);
        assert!(done.log.iter().any(|l| l.1.contains("换一组客户端")), "任务记录里要写一句换了客户端");
        let calls = std::fs::read_to_string(&calls).unwrap();
        let lines: Vec<&str> = calls.lines().collect();
        // 读取 → 下载（403）→ 换客户端重新读取 → 下载
        assert_eq!(lines.len(), 4, "{calls}");
        assert!(lines[0].contains("-J") && !lines[0].contains("player_client"));
        assert!(!lines[1].contains("-J") && !lines[1].contains("player_client"));
        assert!(lines[2].contains("-J") && lines[2].contains("player_client"));
        assert!(!lines[3].contains("-J") && lines[3].contains("player_client"));
        assert!(file.exists());
    }

    /// 点「重新打开」装更新：正在下载、排队的停下来做记号，新版打开后按记号接着下。
    /// 任务编号每次打开都重新排（Devin 的 Linux D5：caf2129 记的是旧编号，新版里对不上，任务一直暂停着）
    #[tokio::test]
    async fn restore_keeps_job_with_bad_section() {
        // 旧版本存下的时间段过不了核对（比如 {start: 0}，就是整个视频）：去掉时间段恢复，不把整条任务丢掉
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), br#"{"autoUpdate": false, "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"}"#).unwrap();
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/a.mp4", "section": {"start": 0.0, "end": null, "precise": false}}, "title": "整个", "job": {"state": "pause", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/b.mp4", "section": {"start": 3.0, "end": 9.0, "precise": false}}, "title": "一段", "job": {"state": "pause", "phase": "dl", "log": []}}
        ]);
        std::fs::write(paths.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let by = |t: &str| core.jobs().into_iter().find(|j| j.title == t);
        let whole = by("整个").expect("时间段不合规的任务也恢复了");
        assert!(whole.section.is_none() && whole.req.section.is_none());
        assert_eq!(by("一段").unwrap().section, Some(Section { start: 3.0, end: Some(9.0), precise: false }));
    }

    /// 恢复出来的任务不带上「地址是网页给的」的记号：主人自己加的还是主人自己加的（重开以后接着下内网里的直链时不被拦），
    /// 浏览器插件嗅探来的还是嗅探来的。存回 queue.json 的也是原来的值
    #[tokio::test]
    async fn restore_keeps_who_added_the_job() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), br#"{"autoUpdate": false, "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"}"#).unwrap();
        let saved = serde_json::json!([
            {"req": {"url": "http://192.168.1.20/a.mp4", "origin": "ui"}, "title": "自己加的", "job": {"state": "pause", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/b.mp4", "from_sniff": true, "origin": "ui"}, "title": "嗅探来的", "job": {"state": "pause", "phase": "dl", "log": []}}
        ]);
        std::fs::write(paths.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let by = |t: &str| core.jobs().into_iter().find(|j| j.title == t).unwrap();
        assert!(!by("自己加的").req.from_sniff && !by("自己加的").req.from_web());
        assert!(by("嗅探来的").req.from_sniff && by("嗅探来的").req.from_web());
        core.persist_queue();
        let q: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(paths.data.join("queue.json")).unwrap()).unwrap();
        let sniff = |t: &str| q.iter().find(|x| x["title"] == t).map(|x| x["req"]["from_sniff"].as_bool().unwrap_or(false));
        assert_eq!((sniff("自己加的"), sniff("嗅探来的")), (Some(false), Some(true)));
    }

    #[tokio::test]
    async fn held_for_update_follows_jobs_across_restart() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), br#"{"autoUpdate": false, "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"}"#).unwrap();
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/a.mp4"}, "title": "下载中", "job": {"state": "run", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/b"}, "title": "排队", "job": {"state": "pause", "phase": "probe", "log": []}},
            {"req": {"url": "https://example.invalid/c.mp4"}, "title": "用户暂停的", "job": {"state": "pause", "phase": "dl", "log": []}}
        ]);
        std::fs::write(paths.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        // 调度器要等这个测试让出线程才会跑：下面一直是同步调用，任务不会真的开始
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let by = |c: &Core, t: &str| c.jobs().into_iter().find(|j| j.title == t).unwrap();
        core.act(by(&core, "下载中").id, JobAction::Resume).unwrap();
        core.act(by(&core, "排队").id, JobAction::Resume).unwrap();
        assert_eq!(core.hold_for_update(), 2, "下载中、排队的停下来；用户自己暂停的不算");
        for t in ["下载中", "排队", "用户暂停的"] {
            assert_eq!(by(&core, t).state, JobState::Pause);
        }
        let q: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(paths.data.join("queue.json")).unwrap()).unwrap();
        let held: Vec<&str> = q.iter().filter(|x| x["held"] == true).filter_map(|x| x["title"].as_str()).collect();
        assert_eq!(held.len(), 2);
        assert!(held.contains(&"下载中") && held.contains(&"排队"));

        // 新版打开：前面多一条完成的任务，编号全都变了
        let dir2 = tempfile::tempdir().unwrap();
        let p2 = Paths::portable(dir2.path());
        p2.ensure().unwrap();
        std::fs::copy(paths.settings(), p2.settings()).unwrap();
        let mut q2 = vec![serde_json::json!({"req": {"url": "https://example.invalid/done.mp4"}, "title": "完成的", "job": {"state": "done", "phase": "done", "log": []}})];
        q2.extend(q);
        std::fs::write(p2.data.join("queue.json"), serde_json::to_vec(&q2).unwrap()).unwrap();
        let core2 = Core::open(Options { paths: p2.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        assert_ne!(by(&core2, "下载中").id, by(&core, "下载中").id, "编号换过了");
        // 记录的最后一句：带记号的还是「先停下，新版打开后接着下」（恢复时不写「点继续接着下」，接着就是「继续」，写了前后矛盾）
        let last = |c: &Core, t: &str| by(c, t).log.last().map(|l| l.1.clone()).unwrap_or_default();
        let restore_line = tr!("Captae 重新打开，任务已恢复，点继续接着下");
        let hold_line = tr!("重新打开 Captae 装更新：先停下，新版打开后接着下");
        assert_eq!(last(&core2, "下载中"), hold_line);
        assert_eq!(last(&core2, "用户暂停的"), restore_line, "没记号的照平时写");
        let resumed = core2.release_held(true);
        assert_eq!(resumed.len(), 2);
        assert_eq!(last(&core2, "下载中"), tr!("继续§任务记录"));
        assert_eq!(by(&core2, "下载中").state, JobState::Queue);
        assert_eq!(by(&core2, "排队").state, JobState::Queue);
        assert_eq!(by(&core2, "用户暂停的").state, JobState::Pause, "用户自己暂停的照旧暂停着");
        assert!(core2.release_held(true).is_empty(), "记号只用一次");
        let q3: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(p2.data.join("queue.json")).unwrap()).unwrap();
        assert!(q3.iter().all(|x| x.get("held").is_none()), "接着下以后 queue.json 里不再有记号");

        // 没更新成（版本没变）：去掉记号，照旧暂停着
        let dir3 = tempfile::tempdir().unwrap();
        let p3 = Paths::portable(dir3.path());
        p3.ensure().unwrap();
        std::fs::copy(paths.settings(), p3.settings()).unwrap();
        std::fs::write(p3.data.join("queue.json"), serde_json::to_vec(&q2).unwrap()).unwrap();
        let core3 = Core::open(Options { paths: p3.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        assert!(core3.release_held(false).is_empty());
        assert_eq!(by(&core3, "下载中").state, JobState::Pause);
        assert_eq!(last(&core3, "下载中"), restore_line, "照旧暂停着的补上「点继续接着下」");
    }

    #[tokio::test]
    async fn restore_after_quit() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        // 上次退出时：一个还在读取信息、一个在下载、一个等选条目、一个失败了；
        // 还有一个是再上一次恢复出来的暂停任务（暂停着、phase 还是 probe）：要接着暂停，不能自己开始下（最后一轮发现的）
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/a"}, "title": "读取中", "job": {"state": "run", "phase": "probe", "log": []}},
            {"req": {"url": "https://example.invalid/b.mp4"}, "title": "下载中", "job": {"state": "run", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/p.mp4"}, "title": "恢复过的暂停", "job": {"state": "pause", "phase": "probe", "log": []}},
            {"req": {"url": "https://x.com/a/status/1"}, "title": "两个视频", "job": {"state": "pause", "phase": "probe", "choose": true, "log": [],
                "entries": [{"id": "1", "title": "#1", "dur": 3.0, "thumb": null, "url": "https://x.com/a/status/1", "n": 1, "item": 1}]}},
            {"req": {"url": "https://vimeo.com/1"}, "title": "失败", "job": {"state": "failed", "phase": "probe", "err": "连接被你的网络拦截了，检查代理设置", "log": [],
                "fail": {"code": "blocked", "message": "连接被你的网络拦截了，检查代理设置", "raw": "certificate verify failed", "action": "retry", "next": "检查代理"}}}
        ]);
        std::fs::write(paths.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        // 调度器要等这个测试让出线程才会跑，所以下面看到的是刚恢复出来的状态
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let jobs = core.jobs();
        let by = |t: &str| jobs.iter().find(|j| j.title == t).cloned().unwrap();
        assert_eq!(by("读取中").state, JobState::Queue, "还在读取信息的自动重新读取");
        assert_eq!(by("下载中").state, JobState::Pause, "下载中的照旧暂停，等用户点继续");
        assert_eq!(by("恢复过的暂停").state, JobState::Pause, "暂停着的接着暂停，再重开几次都一样");
        let c = by("两个视频");
        assert!(c.choose && c.state == JobState::Pause && c.entries.len() == 1);
        let f = by("失败");
        assert_eq!((f.state, f.fail.as_ref().map(|x| x.code)), (JobState::Failed, Some(crate::errors::ErrorCode::Blocked)));
        let v = serde_json::to_value(&f).unwrap();
        assert_eq!((v["err"].as_str(), v["fail"]["action"].as_str()), (Some("连接被你的网络拦截了，检查代理设置"), Some("retry")));
        drop(core);

        // 下载中退出、重新打开（变成暂停）、再取消：直链下到一半的文件和 yt-dlp 的中间目录都要删掉（集成和收尾时查出来的）
        let dir3 = tempfile::tempdir().unwrap();
        let p3 = Paths::portable(dir3.path());
        p3.ensure().unwrap();
        std::fs::write(p3.settings(), br#"{"autoUpdate": false, "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"}"#).unwrap();
        let half = p3.movies.join("half.mp4");
        std::fs::create_dir_all(&p3.movies).unwrap();
        std::fs::write(&half, b"partial").unwrap();
        std::fs::write(p3.movies.join("half.mp4.aria2"), b"ctl").unwrap();
        let page = "https://example.invalid/watch/9";
        let ytmp = crate::engine::ytdlp::temp_dir(&p3.movies, page, None, None);
        std::fs::create_dir_all(&ytmp).unwrap();
        std::fs::write(ytmp.join("x.mp4.part"), b"partial").unwrap();
        // 下完、进了素材库、正在执行预设里后面的步骤时退出：取消只停掉预设，素材文件不能删
        let kept = p3.movies.join("kept.mp4");
        std::fs::write(&kept, b"in library").unwrap();
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/half.mp4"}, "title": "直链下到一半", "job": {"state": "run", "phase": "dl", "path": half, "size": 10.0, "got": 4.0, "log": []}},
            {"req": {"url": page}, "title": "网页下到一半", "job": {"state": "run", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/kept.mp4"}, "title": "预设做到一半", "job": {"state": "run", "phase": "post", "path": kept, "assetId": 1, "log": []}}
        ]);
        std::fs::write(p3.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let core = Core::open(Options { paths: p3.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let by = |t: &str| core.jobs().into_iter().find(|j| j.title == t).unwrap();
        let a = by("直链下到一半");
        assert_eq!((a.state, a.path.as_deref()), (JobState::Pause, Some(half.as_path())));
        core.act(a.id, JobAction::Cancel).unwrap();
        core.act(by("网页下到一半").id, JobAction::Cancel).unwrap();
        assert!(!half.exists() && !p3.movies.join("half.mp4.aria2").exists(), "直链下到一半的文件要删掉");
        assert!(!ytmp.exists() && !p3.movies.join(".captae-tmp").exists(), "yt-dlp 的中间目录要删掉");
        let k = by("预设做到一半");
        assert_eq!(k.asset_id, Some(1), "恢复时要记得它已经进了素材库");
        core.act(k.id, JobAction::Cancel).unwrap();
        assert!(kept.exists(), "已经进了素材库的文件，取消时不能删");

        // 命令行、MCP 临时起的 Core（不恢复队列）不写 queue.json
        let dir2 = tempfile::tempdir().unwrap();
        let p2 = Paths::portable(dir2.path());
        p2.ensure().unwrap();
        std::fs::write(p2.data.join("queue.json"), b"[]").unwrap();
        let tmp = Core::open(Options { paths: p2.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        tmp.add(AddRequest { url: "https://example.invalid/c.mp4".into(), ..Default::default() }).unwrap();
        assert_eq!(std::fs::read(p2.data.join("queue.json")).unwrap(), b"[]");
    }

    /// 移除失败的任务：直链下在保存位置的半个文件、yt-dlp 的中间目录一起删（以前只有取消才删，失败的移除以后一直留着）；
    /// 列表里还有同一个链接的任务时不删（中间目录按链接算，可能是它的）；下完的只是从列表里拿掉
    #[tokio::test]
    async fn remove_failed_cleans_partial() {
        let dir = tempfile::tempdir().unwrap();
        let p = Paths::portable(dir.path());
        p.ensure().unwrap();
        std::fs::write(p.settings(), br#"{"autoUpdate": false, "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c"}"#).unwrap();
        std::fs::create_dir_all(&p.movies).unwrap();
        let half = p.movies.join("half.mp4");
        std::fs::write(&half, b"partial").unwrap();
        std::fs::write(p.movies.join("half.mp4.aria2"), b"ctl").unwrap();
        let page = "https://example.invalid/watch/9";
        let ytmp = crate::engine::ytdlp::temp_dir(&p.movies, page, None, None);
        std::fs::create_dir_all(&ytmp).unwrap();
        std::fs::write(ytmp.join("x.mp4.part"), b"partial").unwrap();
        let done = p.movies.join("done.mp4");
        std::fs::write(&done, b"in library").unwrap();
        let fail = serde_json::json!({"code": "blocked", "message": "x", "raw": "", "action": "retry", "next": ""});
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/half.mp4"}, "title": "直链失败", "job": {"state": "failed", "phase": "dl", "path": half, "log": [], "fail": fail}},
            {"req": {"url": page}, "title": "网页失败", "job": {"state": "failed", "phase": "dl", "log": [], "fail": fail}},
            {"req": {"url": page}, "title": "同一个网页暂停着", "job": {"state": "pause", "phase": "dl", "log": []}},
            {"req": {"url": "https://example.invalid/done.mp4"}, "title": "下完了", "job": {"state": "done", "phase": "done", "path": done, "assetId": 1, "log": []}}
        ]);
        std::fs::write(p.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let core = Core::open(Options { paths: p.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let by = |t: &str| core.jobs().into_iter().find(|j| j.title == t).unwrap();
        assert_eq!(by("直链失败").state, JobState::Failed);
        core.act(by("直链失败").id, JobAction::Remove).unwrap();
        assert!(!half.exists() && !p.movies.join("half.mp4.aria2").exists(), "失败的直链移除以后，半个文件要删掉");
        core.act(by("网页失败").id, JobAction::Remove).unwrap();
        assert!(ytmp.exists(), "同一个链接还有任务：中间目录可能是它的，不删");
        core.act(by("下完了").id, JobAction::Remove).unwrap();
        assert!(done.exists(), "下完的只从列表里拿掉");
        core.act(by("同一个网页暂停着").id, JobAction::Remove).unwrap();
        assert!(!ytmp.exists() && !p.movies.join(".captae-tmp").exists(), "这个链接没有别的任务了：中间目录删掉");
    }

    // ------------------------------------------------------------------ 录直播「停止并保存」（集成和收尾）

    /// 假的 yt-dlp：读取时说「正在直播」；下载时往中间目录的 live.mp4.part 一直写，记下自己的进程号。
    /// `on_int` 是收到 SIGINT 时做的事（shell 的 trap）
    #[cfg(unix)]
    fn fake_live_ytdlp(dir: &Path, on_int: &str) -> (PathBuf, PathBuf) {
        let pidf = dir.join("ytdlp.pid");
        let fake = dir.join("yt-dlp");
        let info = r#"{"id":"live1","title":"直播测试","live_status":"is_live","is_live":true,"ext":"mp4","protocol":"m3u8_native","url":"https://example.invalid/live.m3u8","formats":[{"format_id":"hls-1","url":"https://example.invalid/live.m3u8","ext":"mp4","protocol":"m3u8_native","vcodec":"avc1","acodec":"mp4a","width":640,"height":360}]}"#;
        let script = format!(
            "#!/bin/sh\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\nhome=\"\"; tmp=\"\"; prev=\"\"\nfor a; do\n  if [ \"$prev\" = \"-P\" ]; then case \"$a\" in temp:*) tmp=\"${{a#temp:}}\";; *) home=\"$a\";; esac; fi\n  prev=\"$a\"\ndone\nmkdir -p \"$tmp\" \"$home\"\necho $$ > '{pid}'\ntrap '{on_int}' INT\nwhile :; do printf '0123456789abcdef' >> \"$tmp/live.mp4.part\"; sleep 0.1; done\n",
            pid = pidf.display()
        );
        crate::tools::testkit::write_script(&fake, &script);
        (fake, pidf)
    }

    /// 下面几个录直播的测试用（假的 yt-dlp 是 sh 脚本，靠 trap 接 SIGINT，只在 unix 上跑）
    #[cfg(unix)]
    async fn until<F: Fn() -> bool>(secs: u64, f: F) -> bool {
        for _ in 0..secs * 20 {
            if f() {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        false
    }

    /// 「停止并保存」只对正在录制的任务有效，录制中不能暂停；停下以后 yt-dlp 自己收尾（收到 SIGINT 给出整理好的文件），
    /// 照常入库，任务完成，记录里写录了多久
    #[cfg(unix)]
    #[tokio::test]
    async fn stop_and_save_recording() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let marker = dir.path().join("got-sigint");
        let on_int = format!("mv \"$tmp/live.mp4.part\" \"$home/live.mp4\"; echo int > \"{}\"; echo \"CAPTAE|F|$home/live.mp4\"; exit 0", marker.display());
        let (fake, _pidf) = fake_live_ytdlp(dir.path(), &on_int);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none", "ytdlpUseAria2": false})).unwrap();
        // 不是录直播的任务：停不了
        let plain = core.add(AddRequest { url: "https://example.invalid/plain.mp4".into(), ..Default::default() }).unwrap();
        core.act(plain.id, JobAction::Pause).unwrap();
        assert!(core.act(plain.id, JobAction::Stop).is_err(), "不是录直播的任务不能「停止并保存」");
        let j = core.add(AddRequest { url: "https://example.com/live/1".into(), record_live: true, output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        assert!(until(15, || core.job(j.id).is_some_and(|x| x.recording() && x.got > 0.0)).await, "没有开始录：{:?}", core.job(j.id).map(|x| x.log));
        let rec = core.job(j.id).unwrap();
        assert!(rec.live && rec.size == 0.0 && rec.rec.as_ref().is_some_and(|r| r.since > 0 && r.raw.as_ref().is_some_and(|p| p.starts_with(&out))), "{:?}", rec.rec);
        assert!(core.act(j.id, JobAction::Pause).is_err(), "录制中不能暂停");
        assert!(core.act(j.id, JobAction::Toggle).is_err(), "录制中不能暂停（切换）");
        core.pause_all();
        assert!(core.job(j.id).unwrap().recording(), "「全部暂停」不动录直播");
        core.act(j.id, JobAction::Stop).unwrap();
        // 点了马上就是「正在保存录到的部分」，不再算在录（不能再点一次停止、也不能暂停）
        let s = core.job(j.id).unwrap();
        assert!(s.phase == Phase::Merge && s.rec.as_ref().is_some_and(|r| r.stopping && r.until.is_some()) && !s.recording(), "{:?}", s.rec);
        assert!(core.act(j.id, JobAction::Pause).is_err(), "保存中也不能暂停");
        core.act(j.id, JobAction::Stop).unwrap();
        let done = tokio::time::timeout(std::time::Duration::from_secs(30), core.wait(j.id)).await.expect("停下以后要在 30 秒内完成").unwrap();
        assert_eq!(done.state, JobState::Done, "{:?}", done.fail);
        assert!(marker.exists(), "yt-dlp 要收到 SIGINT 自己收尾");
        let path = done.path.clone().unwrap();
        assert_eq!(path, out.join("live.mp4"));
        assert!(path.exists() && std::fs::metadata(&path).unwrap().len() > 0);
        let a = core.lib.get(done.asset_id.unwrap()).unwrap().unwrap();
        assert_eq!(a.path, path, "录到的放进了素材库");
        // 最后一轮第 2 项：标成直播录像，插件再查这个直播链接时不说「下载过了」
        assert!(a.live, "录直播录下来的要标成 live");
        // 插件宿主只在桌面端（desktop feature）；手机端这套配置跑测试时跳过这一段
        #[cfg(feature = "desktop")]
        {
            let chk = crate::native_host::check(&core.lib, &core.paths, &crate::native_host::CheckReq { urls: vec!["https://example.com/live/1".into()], page_url: Some("https://example.com/live/1".into()) }).unwrap();
            assert_eq!(chk["found"], false, "录过的直播链接不算下载过了");
        }
        let r = done.rec.clone().unwrap();
        assert!(r.until.is_some_and(|u| u >= r.since) && !r.stopping && !r.interrupted);
        assert!(done.log.iter().any(|l| l.1.contains("停止录制")) && done.log.iter().any(|l| l.1.starts_with("录了")), "{:?}", done.log);
        assert!(!out.join(".captae-tmp").exists(), "中间目录删掉了");
        // 录完的任务不再算在录
        assert!(core.act(j.id, JobAction::Stop).is_err());
    }

    /// 收尾修补第 2 项：设了最多录多久（record_max_secs），录满了自动「停止并保存」，记录里写明；没设的照旧一直录
    #[cfg(unix)]
    #[tokio::test]
    async fn full_recording_stops_itself() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let on_int = "mv \"$tmp/live.mp4.part\" \"$home/live.mp4\"; echo \"CAPTAE|F|$home/live.mp4\"; exit 0";
        let (fake, _pidf) = fake_live_ytdlp(dir.path(), on_int);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none", "ytdlpUseAria2": false})).unwrap();
        let j = core.add(AddRequest { url: "https://example.com/live/2".into(), record_live: true, record_max_secs: Some(2), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        assert!(until(15, || core.job(j.id).is_some_and(|x| x.recording())).await, "没有开始录：{:?}", core.job(j.id).map(|x| x.log));
        let rec = core.job(j.id).unwrap();
        assert_eq!(rec.rec.as_ref().and_then(|r| r.max), Some(2), "界面要知道最多录多久");
        assert_eq!(serde_json::to_value(&rec).unwrap()["rec"]["max"], 2);
        assert!(rec.log.iter().any(|l| l.1.contains("最多录 2 秒")), "{:?}", rec.log);
        let done = tokio::time::timeout(std::time::Duration::from_secs(30), core.wait(j.id)).await.expect("录满以后要自己停下、在 30 秒内完成").unwrap();
        assert_eq!(done.state, JobState::Done, "{:?}", done.fail);
        let r = done.rec.clone().unwrap();
        let took = r.until.unwrap() - r.since;
        assert!(r.full && (2000..4000).contains(&took), "录满 2 秒自动停（误差一秒以内）：{took}ms {r:?}");
        assert!(done.log.iter().any(|l| l.1.contains("录满设定的 2 秒，自动停止")), "{:?}", done.log);
        assert!(done.path.as_ref().is_some_and(|p| p.exists()) && done.asset_id.is_some(), "录到的照常整理、入库");
        // AI 助手拿到的结果里写着为什么停
        let v = crate::agent::job_result(&core, &done);
        assert!(v["recording"]["note"].as_str().is_some_and(|n| n.contains("录满设定的 2 秒")), "{v}");
        assert_eq!(limit_label(600), "10 分钟");
        assert_eq!(limit_label(10800), "3 小时");
        assert_eq!(limit_label(5400), "1 小时 30 分");
        assert_eq!(limit_label(6), "6 秒");
        assert_eq!(limit_label(90), "1 分 30 秒");
    }

    /// 取消录直播 = 不要了：录制的进程结束，录到的部分删掉，不进素材库
    #[cfg(unix)]
    #[tokio::test]
    async fn cancel_recording_deletes_it() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let (fake, pidf) = fake_live_ytdlp(dir.path(), "exit 1");
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none"})).unwrap();
        let j = core.add(AddRequest { url: "https://example.com/live/2".into(), record_live: true, output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        assert!(until(15, || core.job(j.id).is_some_and(|x| x.recording() && x.got > 0.0)).await);
        let pid: u32 = std::fs::read_to_string(&pidf).unwrap().trim().parse().unwrap();
        let tmp = core.job(j.id).unwrap().rec.unwrap().raw.unwrap();
        assert!(tmp.join("live.mp4.part").exists());
        core.act(j.id, JobAction::Cancel).unwrap();
        assert!(core.job(j.id).is_none());
        assert!(until(5, || !crate::tools::test_alive(pid)).await, "取消以后录制的进程 {pid} 还在");
        assert!(!tmp.exists() && !out.join(".captae-tmp").exists(), "录到的部分要删掉");
        assert_eq!(core.lib.count().unwrap(), 0, "不进素材库");
    }

    /// 取消以后还没停下来的那部分再来问任务：不 panic，也不弄坏队列的锁
    #[tokio::test]
    async fn snapshot_after_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        for a in [JobAction::Cancel, JobAction::Remove] {
            let j = core.add(AddRequest { url: "http://127.0.0.1:9/a.m3u8".into(), ..Default::default() }).unwrap();
            let h = core.handle(j.id);
            core.act(j.id, a).unwrap();
            assert_eq!(h.snapshot().url, j.url);
            assert!(h.update(|_| ()).is_none());
            assert!(core.job(j.id).is_none() && core.jobs().is_empty());
        }
    }

    /// 主列表和它里面某一档分别加进来，中间目录是同一个：取消一个，不能删掉另一个正在用的；下完的不算在用
    #[tokio::test]
    async fn cancel_keeps_playlist_of_other_job() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let (master, media) = ("http://127.0.0.1:9/master.m3u8", "http://127.0.0.1:9/720.m3u8");
        let v = |uri: &str| Variant { r: String::new(), p: String::new(), b: 0.0, mb: 0.0, bps: 0.0, uri: uri.into(), audio: None };
        for (state, kept) in [(JobState::Pause, true), (JobState::Done, false)] {
            let a = core.add(AddRequest { url: master.into(), ..Default::default() }).unwrap();
            let b = core.add(AddRequest { url: media.into(), ..Default::default() }).unwrap();
            for id in [a.id, b.id] {
                core.stop(id);
            }
            core.handle(a.id).update(|j| j.vars = vec![v(media)]);
            core.handle(b.id).update(|j| j.state = state);
            let (own, shared) = (hls::work_dir(&core.paths, master), hls::work_dir(&core.paths, media));
            for d in [&own, &shared] {
                std::fs::create_dir_all(d).unwrap();
            }
            core.act(a.id, JobAction::Cancel).unwrap();
            assert!(core.sweep_cancelled(a.id));
            assert!(!own.exists());
            assert_eq!(shared.exists(), kept);
            core.act(b.id, JobAction::Remove).unwrap();
            let _ = std::fs::remove_dir_all(&shared);
        }
        // 同一个主列表加了两次、选的清晰度不一样：取消一个，删它自己那一档，留着另一个的
        let ids = [0, 1].map(|k| {
            let j = core.add(AddRequest { url: master.into(), quality: Some(k.to_string()), ..Default::default() }).unwrap();
            core.stop(j.id);
            core.handle(j.id).update(|j| {
                (j.vars, j.v_idx, j.state) = (vec![v("http://127.0.0.1:9/1080.m3u8"), v(media)], k, JobState::Pause);
            });
            j.id
        });
        let dirs = ["http://127.0.0.1:9/1080.m3u8", media].map(|u| hls::work_dir(&core.paths, u));
        for d in &dirs {
            std::fs::create_dir_all(d).unwrap();
        }
        core.act(ids[0], JobAction::Cancel).unwrap();
        assert!(!dirs[0].exists() && dirs[1].exists());
    }

    /// 同一个链接加了两次（比如两档清晰度）：取消排着的那个，正在下的那个的中间文件、读到的信息都留着。
    /// 原来按链接算出目录就整个删掉，正在下的跟着失败
    #[tokio::test]
    async fn cancel_keeps_files_of_same_link() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let url = "https://1.1.1.1/watch/1";
        let add = |q: &str| core.add(AddRequest { url: url.into(), quality: Some(q.into()), output_dir: Some(out.clone()), ..Default::default() }).unwrap().id;
        let (a, b) = (add("1080p"), add("480p"));
        for id in [a, b] {
            core.act(id, JobAction::Pause).unwrap();
        }
        let (tmp, info) = (ytdlp::temp_dir(&out, url, None, None), info_json_path(&core.paths, url, None));
        let make = || {
            std::fs::create_dir_all(&tmp).unwrap();
            std::fs::create_dir_all(info.parent().unwrap()).unwrap();
            std::fs::write(&info, "{}").unwrap();
        };
        make();
        core.handle(a).update(|j| j.tmp = Some(tmp.clone()));
        core.act(b, JobAction::Cancel).unwrap();
        assert!(tmp.exists() && info.exists());
        // 没有别人用了，才删
        core.act(a, JobAction::Cancel).unwrap();
        assert!(!tmp.exists() && !info.exists());
    }

    /// 播放列表停下来等选条目时，「全部继续」「马上开始」都不动它：原来会重新读一遍，这次没读到的话选到一半的列表就没了
    #[tokio::test]
    async fn resume_all_leaves_lists_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let id = core.add(AddRequest { url: "https://1.1.1.1/list".into(), ..Default::default() }).unwrap().id;
        core.act(id, JobAction::Pause).unwrap();
        core.handle(id).update(|j| j.choose = true);
        core.resume_all();
        for a in [JobAction::Resume, JobAction::Toggle, JobAction::Now] {
            core.act(id, a).unwrap();
            let j = core.job(id).unwrap();
            assert!(j.state == JobState::Pause && !j.boost, "{a:?}");
        }
    }

    /// 调度器正在排的时候点「全部暂停」：暂停了的不会又被开始。原来是先停下、再记成暂停，调度器正好在中间看到的话会再开始一次，
    /// 界面上写着已暂停，其实还在下
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn paused_jobs_stay_paused() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let fake = dir.path().join("yt-dlp");
        crate::tools::testkit::write_script(&fake, "#!/bin/sh\nexec sleep 60\n");
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "concurrency": 16})).unwrap();
        for n in 0..24 {
            core.add(AddRequest { url: format!("https://1.1.1.1/watch/{n}"), ..Default::default() }).unwrap();
        }
        for round in 0..40 {
            core.resume_all();
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            core.pause_all();
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let left: Vec<JobId> = core.running.lock().unwrap().keys().copied().collect();
            assert!(left.is_empty(), "第 {round} 次：{left:?} 暂停了还在下");
            assert!(core.jobs().iter().all(|j| j.state == JobState::Pause), "第 {round} 次");
        }
    }

    /// 要不要放进列表名字的文件夹：一次选了几个才放；多视频帖子、AI 助手指定了位置的不放；合集里的一条又分 P 时还在合集的文件夹里
    #[tokio::test]
    async fn folder_only_for_lists() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let e = |n: u32, item: Option<u32>| Entry { id: n.to_string(), title: format!("第 {n} 集"), dur: None, thumb: None, url: format!("https://www.bilibili.com/video/BV1jRNkz5Eo8?p={n}"), n, item };
        let mut list = core.add(AddRequest { url: "https://www.bilibili.com/video/BV1jRNkz5Eo8".into(), ..Default::default() }).unwrap();
        list.title = "一套课".into();
        list.list_kind = Some("post".into());
        let (a, b) = (e(1, None), e(2, None));
        let want = Some("一套课".to_string());
        assert_eq!(folder_of(&list, &[&a, &b]), want);
        assert_eq!(folder_of(&list, &[&a]), None);
        // 条目没有自己的地址：帖子里的几个视频不放，播放列表照样放
        let (x, y) = (e(1, Some(1)), e(2, Some(2)));
        assert_eq!(folder_of(&list, &[&x, &y]), None);
        list.list_kind = Some("playlist".into());
        assert_eq!(folder_of(&list, &[&x, &y]), want);
        // 自己挑了保存位置：界面上挑的照样分，AI 助手、命令行写明的不分
        list.req.output_dir = Some("/tmp/x".into());
        assert_eq!(folder_of(&list, &[&a, &b]), want);
        list.req.origin = Some("agent:Claude".into());
        assert_eq!(folder_of(&list, &[&a, &b]), None);
        list.req.folder = Some("外面的合集".into());
        assert_eq!(folder_of(&list, &[&a]).as_deref(), Some("外面的合集"));
    }

    /// 从列表里选几个：都进列表名字的文件夹，再选一次直接用那里面的；只选一个还放在保存位置；中间目录不留下
    #[cfg(unix)]
    #[tokio::test]
    async fn chosen_items_share_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let clip = dir.path().join("clip.mp4");
        if !make_media(&["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10", "-t", "1", "-c:v", "libx264", "-pix_fmt", "yuv420p"], &clip) || crate::tools::which("ffprobe").is_none() {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        }
        let calls = dir.path().join("calls");
        // 假的 yt-dlp：/list 是一个列表，/v/<n> 是里面的视频
        let list = r#"{"_type":"playlist","id":"L","title":"一套课：上/下","entries":[{"_type":"url","id":"v1","title":"1","url":"https://1.1.1.1/v/1"},{"_type":"url","id":"v2","title":"2","url":"https://1.1.1.1/v/2"},{"_type":"url","id":"v3","title":"3","url":"https://1.1.1.1/v/3"}]}"#;
        let one = r#"{"id":"v'$n'","title":"第 '$n' 集","duration":1,"ext":"mp4","width":160,"height":90,"formats":[{"format_id":"0","url":"https://1.1.1.1/f","ext":"mp4","width":160,"height":90,"vcodec":"avc1","acodec":"none"}]}"#;
        let fake = crate::tools::testkit::fake(
            dir.path(),
            "yt-dlp",
            &format!(
                "home=''; prev=''; probe=''; info=''; last=''\nfor a; do\n  [ \"$a\" = \"-J\" ] && probe=1\n  if [ \"$prev\" = \"-P\" ]; then case \"$a\" in temp:*) ;; *) home=\"$a\";; esac; fi\n  [ \"$prev\" = \"--load-info-json\" ] && info=\"$a\"\n  prev=\"$a\"; last=\"$a\"\ndone\n\
                 if [ -n \"$probe\" ]; then\n  case \"$last\" in */list) echo '{list}';; *) n=\"${{last##*/}}\"; echo '{one}';; esac\n  exit 0\nfi\n\
                 n=$(sed -n 's/.*\"id\":\"v\\([0-9]\\)\".*/\\1/p' \"$info\")\necho $n >> '{calls}'; mkdir -p \"$home\"; cp '{clip}' \"$home/第 $n 集.mp4\"\necho \"CAPTAE|I|v$n\"; echo \"CAPTAE|F|$home/第 $n 集.mp4\"\n",
                calls = calls.display(),
                clip = clip.display()
            ),
            "",
        );
        let core = offline_core(dir.path()).await;
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "proxyMode": "none", "ytdlpUseAria2": false})).unwrap();
        let out = dir.path().join("out");
        let pick = |ids: &'static [&'static str]| {
            let (core, out) = (core.clone(), out.clone());
            async move {
                let j = run_job(&core, AddRequest { url: "https://1.1.1.1/list".into(), output_dir: Some(out), ..Default::default() }).await;
                assert!(j.choose, "{:?}", j.fail);
                let ids: Vec<String> = ids.iter().map(|s| s.to_string()).collect();
                let mut got = vec![];
                for n in core.choose(j.id, &ids).unwrap() {
                    let d = core.wait(n.id).await.unwrap();
                    assert_eq!(d.state, JobState::Done, "{:?}", d.fail);
                    got.push(d.path.unwrap());
                }
                got
            }
        };
        let folder = out.join("一套课：上_下");
        assert_eq!(pick(&["v1", "v2"]).await, [folder.join("第 1 集.mp4"), folder.join("第 2 集.mp4")]);
        assert_eq!(pick(&["v3"]).await, [out.join("第 3 集.mp4")]);
        assert_eq!(pick(&["v1", "v2"]).await, [folder.join("第 1 集.mp4"), folder.join("第 2 集.mp4")]);
        assert_eq!(std::fs::read_to_string(&calls).unwrap().lines().count(), 3, "已经有的不重新下");
        assert!(!out.join(".captae-tmp").exists() && !folder.join(".captae-tmp").exists());
    }

    /// 取消一个直接写进合集文件夹的（直链、播客）：半截删掉，文件夹空了也删，还有别的文件就留着
    #[tokio::test]
    async fn cancelled_items_leave_no_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let folder = dir.path().join("播客");
        let add = |n: u32| {
            let j = core.add(AddRequest { url: format!("https://127.0.0.1:9/{n}.mp3"), folder: Some("播客".into()), output_dir: Some(dir.path().into()), ..Default::default() }).unwrap();
            core.stop(j.id);
            let p = folder.join(format!("{n}.mp3"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&p, "半截").unwrap();
            core.handle(j.id).update(|j| (j.path, j.state) = (Some(p.clone()), JobState::Pause));
            j.id
        };
        let (a, b) = (add(1), add(2));
        core.act(a, JobAction::Cancel).unwrap();
        assert!(!folder.join("1.mp3").exists() && folder.join("2.mp3").exists());
        core.act(b, JobAction::Cancel).unwrap();
        assert!(!folder.exists());
    }

    /// 删中间目录时还有程序在往里写（取消录直播，yt-dlp 还没结束）：照样删干净
    #[cfg(unix)]
    #[test]
    fn dir_being_written_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..200 {
            let tmp = dir.path().join(i.to_string());
            std::fs::create_dir_all(&tmp).unwrap();
            let part = tmp.join("live.mp4.part");
            std::fs::write(&part, "x").unwrap();
            // 上次删到一半剩下的也一起清掉
            std::fs::create_dir_all(dir.path().join(format!("{i}.del/left"))).unwrap();
            // 目录没了就写不进去，自己停下
            let writer = std::thread::spawn(move || while std::fs::OpenOptions::new().append(true).create(true).open(&part).is_ok() {});
            remove_busy_dir(&tmp);
            // 没删掉的话先让写的那个停下，再报错
            let left = std::fs::read_dir(dir.path()).unwrap().count();
            while tmp.exists() {
                let _ = std::fs::remove_dir_all(&tmp);
            }
            writer.join().unwrap();
            assert_eq!(left, 0, "第 {i} 次没删干净");
        }
    }

    /// 用真的 ffmpeg 做几秒测试画面（没有 ffmpeg 的机器上跳过这几个测试）
    fn make_media(args: &[&str], out: &Path) -> bool {
        let Some(ff) = crate::tools::which("ffmpeg") else { return false };
        std::process::Command::new(ff).args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().is_ok_and(|s| s.success()) && out.exists()
    }

    /// 去掉赞助片段走一遍（sponsor.rs）：查标注（只发编号哈希的前 4 位）、下完剪掉、文件名不变、网站字幕对上剪完以后的时间；
    /// 同样的要求再下直接用那一份，不去的和去掉的各是各的；查不到时整个下载并说明
    #[cfg(unix)]
    #[tokio::test]
    async fn skips_sponsors() {
        use std::io::{Read, Write};
        let dir = tempfile::tempdir().unwrap();
        let (src, calls) = (dir.path().join("src.mp4"), dir.path().join("calls"));
        // 0–20 秒红、20–40 秒蓝（赞助）、40–90 秒绿，2 秒一个关键帧
        let graph = "color=red:s=160x90:r=25:d=20[a];color=blue:s=160x90:r=25:d=20[b];color=green:s=160x90:r=25:d=50[c];[a][b][c]concat=n=3";
        if crate::tools::which("ffprobe").is_none() || !make_media(&["-f", "lavfi", "-i", graph, "-f", "lavfi", "-i", "sine=duration=90", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "50", "-sc_threshold", "0", "-c:a", "aac", "-shortest"], &src) {
            eprintln!("没有 ffmpeg / ffprobe，跳过");
            return;
        }
        // 标注服务：jNQXAC9IVRw 有一段 20–41 秒的（41 收到关键帧 40）；别的视频报 500
        let id = "jNQXAC9IVRw";
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", srv.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let asked2 = asked.clone();
        std::thread::spawn(move || {
            for c in srv.incoming() {
                let Ok(mut c) = c else { continue };
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_string();
                let ok = !line.contains("intro");
                asked2.lock().unwrap().push(line);
                let body = if ok { format!(r#"[{{"videoID":"other","segments":[{{"category":"sponsor","actionType":"skip","segment":[0,80],"videoDuration":90}}]}},{{"videoID":"{id}","segments":[{{"category":"sponsor","actionType":"skip","segment":[20,41],"videoDuration":90}}]}}]"#) } else { String::new() };
                let _ = write!(c, "HTTP/1.1 {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", if ok { "200 OK" } else { "500 Oops" }, body.len());
            }
        });
        std::env::set_var("CAPTAE_SPONSORBLOCK_API", &api);
        let info = format!(r#"{{"id":"{id}","title":"With ads","duration":90,"ext":"mp4","extractor_key":"Youtube","width":160,"height":90,"uploader":"Me","chapters":[{{"start_time":0,"end_time":20,"title":"open"}},{{"start_time":20,"end_time":40,"title":"ad"}},{{"start_time":40,"end_time":90,"title":"main"}}],"formats":[{{"format_id":"18","width":160,"height":90,"vcodec":"avc1","acodec":"mp4a","ext":"mp4"}}]}}"#);
        let fake = dir.path().join("yt-dlp");
        // 读信息、下字幕（写进 -P / -o 给的地方）、下视频
        crate::tools::testkit::write_script(
            &fake,
            &format!(
                "#!/bin/sh\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\nhome=''; prev=''; o=''\nfor a; do\n  if [ \"$prev\" = \"-P\" ]; then case \"$a\" in temp:*) ;; *) home=\"${{a#home:}}\";; esac; fi\n  if [ \"$prev\" = \"-o\" ]; then o=\"$a\"; fi\n  prev=\"$a\"\ndone\n\
                 case \"$*\" in *--skip-download*) d=$(dirname \"$o\"); [ -n \"$home\" ] && d=\"$home\"; mkdir -p \"$d\"; printf '1\\n00:00:10,000 --> 00:00:12,000\\nbefore\\n\\n2\\n00:00:25,000 --> 00:00:28,000\\nbuy now\\n\\n3\\n00:00:50,000 --> 00:00:52,000\\nafter\\n' > \"$d/sub.en-orig.srt\"; exit 0;; esac\n\
                 echo x >> '{c}'; mkdir -p \"$home\"; cp '{s}' \"$home/With ads.mp4\"\necho 'CAPTAE|I|{id}'; echo \"CAPTAE|F|$home/With ads.mp4\"\n",
                c = calls.display(),
                s = src.display(),
            ),
        );
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "proxyMode": "none", "ytdlpUseAria2": false})).unwrap();
        let out = dir.path().join("out");
        let url = format!("https://www.youtube.com/watch?v={id}");
        let req = |skip: Option<bool>| AddRequest { url: url.clone(), output_dir: Some(out.clone()), skip_sponsors: skip, ..Default::default() };
        let ran = || std::fs::read_to_string(&calls).map(|s| s.lines().count()).unwrap_or(0);

        let j = run_job(&core, req(Some(true))).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        let cut = j.sponsor.expect("任务上记着去掉了多少");
        assert!(cut.n == 1 && (cut.secs - 20.0).abs() < 0.2, "{cut:?}");
        let p = j.path.clone().unwrap();
        assert_eq!(p, out.join("With ads.mp4"), "还叫原来的名字");
        assert_eq!(std::fs::read_dir(&out).unwrap().filter(|e| e.as_ref().unwrap().path().is_file()).count(), 1, "不留下完整的那一份");
        let a = core.lib.get(j.asset_id.unwrap()).unwrap().unwrap();
        assert!((a.duration.unwrap() - 70.0).abs() < 0.5 && !a.clip, "{:?}", a.duration);
        // 接缝前是红的、接缝后是绿的，蓝的一帧都没有
        let color = |at: &str| {
            let o = std::process::Command::new(crate::tools::which("ffmpeg").unwrap()).args(["-v", "error", "-ss", at, "-i"]).arg(&p).args(["-frames:v", "1", "-vf", "scale=1:1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap().stdout;
            ["red", "green", "blue"][(0..3).max_by_key(|i| o[*i]).unwrap()]
        };
        assert_eq!([color("19"), color("20.6"), color("60")], ["red", "green", "green"]);
        // 编号没发出去，只有哈希的前 4 位
        let q = asked.lock().unwrap().clone();
        assert!(q.len() == 1 && q[0].starts_with("GET /api/skipSegments/") && !q[0].contains(id), "{q:?}");

        // 网站字幕：赞助里的那句不要，后面的往前挪 20 秒
        let o = crate::subtitle::SubOpts { source: crate::subtitle::Source::Platform, language: Some("en-orig".into()), ..Default::default() };
        let s = crate::subtitle::run(&core, a.id, &a.url, &a.path, &o, |_| {}).await.unwrap();
        let got: Vec<(i64, &str)> = s.list.iter().map(|c| (c.start.round() as i64, c.text.as_str())).collect();
        assert_eq!(got, vec![(10, "before"), (30, "after")]);

        // 再要一次同样的：直接用那一份，任务上照样写着去掉了多少
        let again = run_job(&core, req(Some(true))).await;
        assert_eq!((ran(), again.asset_id, again.sponsor.map(|s| s.n)), (1, j.asset_id, Some(1)));
        // 这次要完整的：重新下，剪过的那一份还在
        let full = run_job(&core, req(None)).await;
        assert!(ran() == 2 && full.asset_id != j.asset_id && full.sponsor.is_none(), "{full:?}");
        let fa = core.lib.get(full.asset_id.unwrap()).unwrap().unwrap();
        assert!((fa.duration.unwrap() - 90.0).abs() < 0.5 && p.exists() && crate::sponsor::of(&core, fa.id).is_none());

        // 和自定义文件名、写进文件的章节一起用：名字照模板，章节跟着往前挪，整章被剪掉的不写
        core.patch_settings(&serde_json::json!({"nameTemplate": "{author}/{title}"})).unwrap();
        let named = run_job(&core, AddRequest { output_dir: Some(dir.path().join("named")), ..req(Some(true)) }).await;
        let np = named.path.clone().unwrap();
        assert_eq!(np, dir.path().join("named/Me/With ads.mp4"), "{:?}", named.log);
        let o = std::process::Command::new(crate::tools::which("ffprobe").unwrap()).args(["-v", "error", "-show_chapters", "-of", "json"]).arg(&np).output().unwrap().stdout;
        let v: serde_json::Value = serde_json::from_slice(&o).unwrap();
        let ch: Vec<(String, i64)> = v["chapters"].as_array().unwrap().iter().map(|c| (c["tags"]["title"].as_str().unwrap().into(), c["start_time"].as_str().unwrap().parse::<f64>().unwrap().round() as i64)).collect();
        assert_eq!(ch, [("open".to_string(), 0), ("main".to_string(), 20)]);
        core.patch_settings(&serde_json::json!({"nameTemplate": ""})).unwrap();

        // 设置里打开，任务不用写；查不到时整个下载，说明原因（这里用「片头」让假服务报错）
        core.patch_settings(&serde_json::json!({"skipSponsors": true, "sponsorKinds": ["intro"]})).unwrap();
        let e = run_job(&core, AddRequest { output_dir: Some(dir.path().join("out2")), ..req(None) }).await;
        assert!(e.state == JobState::Done && e.sponsor.is_none() && e.log.iter().any(|l| l.2 == "warn" && l.1.contains("SponsorBlock")), "{:?}", e.log);
        std::env::remove_var("CAPTAE_SPONSORBLOCK_API");
    }

    /// 同一个链接选了不同的清晰度（2026-12-24 发 1.0 前补测发现）：各下各的，不拿以前下的另一档交差；同一档再下才直接用。
    /// 中间目录按链接算、两个任务是同一个，所以同时加的也一个下完再下另一个
    #[cfg(unix)]
    #[tokio::test]
    async fn same_link_other_quality_is_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let (big, small, calls) = (dir.path().join("big.mp4"), dir.path().join("small.mp4"), dir.path().join("calls"));
        let mk = |size: &str, p: &Path| make_media(&["-f", "lavfi", "-i", &format!("testsrc2=size={size}:rate=10"), "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p"], p);
        if crate::tools::which("ffprobe").is_none() || !mk("320x180", &big) || !mk("160x90", &small) {
            eprintln!("没有 ffmpeg / ffprobe，跳过");
            return;
        }
        let info = r#"{"id":"v1","title":"Two sizes","duration":2,"ext":"mp4","extractor_key":"Generic","width":320,"height":180,"formats":[{"format_id":"a","vcodec":"none","acodec":"aac","ext":"m4a"},{"format_id":"s","width":160,"height":90,"vcodec":"h264","ext":"mp4"},{"format_id":"b","width":320,"height":180,"vcodec":"h264","ext":"mp4"}]}"#;
        let fake = dir.path().join("yt-dlp");
        crate::tools::testkit::write_script(
            &fake,
            &format!(
                "#!/bin/sh\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\nhome=''; prev=''; src='{b}'\nfor a; do\n  if [ \"$prev\" = \"-P\" ]; then case \"$a\" in temp:*) ;; *) home=\"${{a#home:}}\";; esac; fi\n  if [ \"$prev\" = \"-f\" ]; then case \"$a\" in *'<=90'*) src='{s}';; esac; fi\n  prev=\"$a\"\ndone\n\
                 echo start >> '{c}'; sleep 0.6; mkdir -p \"$home\"; cp \"$src\" \"$home/Two sizes.mp4\"; echo end >> '{c}'\necho 'CAPTAE|I|v1'; echo \"CAPTAE|F|$home/Two sizes.mp4\"\n",
                b = big.display(),
                s = small.display(),
                c = calls.display()
            ),
        );
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "proxyMode": "none", "ytdlpUseAria2": false, "concurrency": 3})).unwrap();
        let out = dir.path().join("out");
        let req = |q: Option<&str>| AddRequest { url: "https://1.1.1.1/watch/1".into(), quality: q.map(str::to_string), output_dir: Some(out.clone()), ..Default::default() };
        // 同时加两档
        let (a, b) = tokio::join!(run_job(&core, req(None)), run_job(&core, req(Some("90p"))));
        let asset = |j: &Job| {
            assert_eq!(j.state, JobState::Done, "{:?}", j.fail);
            core.lib.get(j.asset_id.unwrap()).unwrap().unwrap()
        };
        let (aa, bb) = (asset(&a), asset(&b));
        assert_eq!(((aa.width, aa.height), (bb.width, bb.height)), ((Some(320), Some(180)), (Some(160), Some(90))));
        assert_ne!(aa.path, bb.path);
        assert_eq!(std::fs::read_to_string(&calls).unwrap(), "start\nend\nstart\nend\n", "一个下完再下另一个");
        // 各再下一次：直接用同一档的那个，不重新下
        assert_eq!(asset(&run_job(&core, req(Some("90p"))).await).id, bb.id);
        assert_eq!(asset(&run_job(&core, req(None)).await).id, aa.id);
        assert_eq!(asset(&run_job(&core, req(Some("1080p"))).await).id, aa.id, "没有 1080p，最大的就是以前那个");
        assert_eq!(std::fs::read_to_string(&calls).unwrap().lines().count(), 4);
    }

    #[cfg(unix)]
    fn ts_args() -> Vec<&'static str> {
        vec!["-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000", "-t", "4", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-f", "mpegts"]
    }

    /// yt-dlp 没收好尾（收到 SIGINT 直接退出、没给文件）：中间目录里写了一半的就是录到的部分，Captae 自己整理成 MP4，照样入库
    #[cfg(unix)]
    #[tokio::test]
    async fn recording_leftover_is_tidied() {
        let dir = tempfile::tempdir().unwrap();
        let ts = dir.path().join("src.ts");
        if !make_media(&ts_args(), &ts) || crate::tools::which("ffprobe").is_none() {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        }
        let out = dir.path().join("out");
        let (fake, _) = fake_live_ytdlp(dir.path(), "exit 1");
        // 下载时先把一段真的 MPEG-TS 放进中间目录（像 ffmpeg 录了 4 秒），再接着写
        let s = std::fs::read_to_string(&fake).unwrap().replace("echo $$ >", &format!("cp '{}' \"$tmp/live.mp4.part\"; echo $$ >", ts.display()));
        let s = s.replace("printf '0123456789abcdef' >> \"$tmp/live.mp4.part\"; ", "");
        std::fs::write(&fake, s).unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": ff.display().to_string(), "proxyMode": "none"})).unwrap();
        let j = core.add(AddRequest { url: "https://example.com/live/3".into(), record_live: true, output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        assert!(until(15, || core.job(j.id).is_some_and(|x| x.recording() && x.got > 0.0)).await);
        core.act(j.id, JobAction::Stop).unwrap();
        let done = tokio::time::timeout(std::time::Duration::from_secs(60), core.wait(j.id)).await.unwrap().unwrap();
        assert_eq!(done.state, JobState::Done, "{:?} {:?}", done.fail, done.log);
        let path = done.path.clone().unwrap();
        assert_eq!(path.extension().unwrap(), "mp4");
        let secs = done.rec.as_ref().and_then(|r| r.secs).unwrap();
        assert!((secs - 4.0).abs() < 0.6, "录到的时长 {secs}");
        assert!(done.log.iter().any(|l| l.1.contains("录了 4 秒") || l.1.contains("录了 3 秒") || l.1.contains("录了 5 秒")), "{:?}", done.log);
        assert!(!out.join(".captae-tmp").exists());
    }

    /// yt-dlp 收尾以后给出的 .mp4 里其实是 MPEG-TS（画面和声音分两路录时它不再转 MP4，2026-11-24 录 YouTube 直播实测）：整理成真正的 MP4，同名
    #[cfg(unix)]
    #[tokio::test]
    async fn stopped_ts_becomes_mp4() {
        let dir = tempfile::tempdir().unwrap();
        let ts = dir.path().join("src.ts");
        if !make_media(&ts_args(), &ts) || crate::tools::which("ffprobe").is_none() {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        }
        let out = dir.path().join("out");
        let on_int = format!("cp '{}' \"$home/live.mp4\"; echo \"CAPTAE|F|$home/live.mp4\"; exit 0", ts.display());
        let (fake, _) = fake_live_ytdlp(dir.path(), &on_int);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": fake.display().to_string(), "ffmpegPath": ff.display().to_string(), "proxyMode": "none"})).unwrap();
        let j = core.add(AddRequest { url: "https://example.com/live/4".into(), record_live: true, output_dir: Some(out.clone()), ..Default::default() }).unwrap();
        assert!(until(15, || core.job(j.id).is_some_and(|x| x.recording() && x.got > 0.0)).await);
        core.act(j.id, JobAction::Stop).unwrap();
        let done = tokio::time::timeout(std::time::Duration::from_secs(60), core.wait(j.id)).await.unwrap().unwrap();
        assert_eq!(done.state, JobState::Done, "{:?} {:?}", done.fail, done.log);
        let path = done.path.clone().unwrap();
        assert_eq!(path, out.join("live.mp4"), "同名");
        let c = crate::ffmpeg::container(&core.toolbox(), &path).await.unwrap();
        assert!(c.contains("mp4") && !c.contains("mpegts"), "{c}");
        assert!(done.rec.as_ref().and_then(|r| r.secs).is_some_and(|s| (s - 4.0).abs() < 0.6));
        assert!(std::fs::read_dir(&out).unwrap().flatten().filter(|e| e.path().is_file()).count() == 1, "只剩整理好的那一个");
    }

    /// Captae 在录直播时退出了：下次打开不重新录，把录到的部分（M3U8 引擎的分段、电台流的文件）整理好放进保存位置和素材库，
    /// 任务完成、写明录制被中断，另外提示一次放在哪
    #[cfg(unix)]
    #[tokio::test]
    async fn interrupted_recording_is_saved_next_time() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let hls_raw = paths.work.join("hls-rec-test-1");
        std::fs::create_dir_all(&hls_raw).unwrap();
        let radio = out.join("radio-stream.mp3");
        let mp3 = ["-f", "lavfi", "-i", "sine=frequency=330:sample_rate=44100", "-t", "4", "-c:a", "libmp3lame", "-b:a", "128k", "-f", "mp3"];
        if !make_media(&ts_args(), &hls_raw.join("video.ts")) || !make_media(&mp3, &radio) || crate::tools::which("ffprobe").is_none() {
            eprintln!("没有 ffmpeg（或者不带 libx264 / libmp3lame），跳过");
            return;
        }
        std::fs::write(out.join("radio-stream.mp3.aria2"), b"x").unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap();
        std::fs::write(paths.settings(), serde_json::to_vec(&serde_json::json!({"ffmpegPath": ff.display().to_string(), "ytdlpPath": "/nonexistent/captae-test/yt-dlp", "aria2Path": "/nonexistent/captae-test/aria2c", "autoUpdate": false, "proxyMode": "none"})).unwrap()).unwrap();
        let since = now_ms() - 60_000;
        let saved = serde_json::json!([
            {"req": {"url": "https://example.invalid/live/index.m3u8", "record_live": true}, "title": "直播 A", "job": {"state": "run", "phase": "dl", "fmt": "MP4", "log": [], "live": true,
                "rec": {"since": since, "raw": hls_raw, "out": out}}},
            {"req": {"url": "https://radio.example.invalid/stream.mp3", "record_live": true}, "title": "电台 B", "job": {"state": "run", "phase": "dl", "fmt": "MP3", "log": [], "live": true,
                "rec": {"since": since, "raw": radio, "out": out}}}
        ]);
        std::fs::write(paths.data.join("queue.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true }).await.unwrap();
        let mut rx = core.subscribe();
        let by = |t: &str| core.jobs().into_iter().find(|j| j.title == t);
        assert!(until(60, || ["直播 A", "电台 B"].iter().all(|t| by(t).is_some_and(|j| !j.state.is_active()))).await, "{:?}", core.jobs().iter().map(|j| (j.title.clone(), j.state, j.log.clone())).collect::<Vec<_>>());
        for t in ["直播 A", "电台 B"] {
            let j = by(t).unwrap();
            assert_eq!(j.state, JobState::Done, "{t}: {:?} {:?}", j.fail, j.log);
            let r = j.rec.clone().unwrap();
            assert!(r.interrupted && r.until.is_some() && r.secs.is_some_and(|s| (s - 4.0).abs() < 0.6), "{t}: {r:?}");
            assert!(j.log.iter().any(|l| l.1.contains("录制被中断")), "{t}: {:?}", j.log);
            assert!(j.asset_id.is_some() && j.path.as_ref().is_some_and(|p| p.starts_with(&out) && p.exists()));
        }
        assert_eq!(by("直播 A").unwrap().path.unwrap().extension().unwrap(), "mp4");
        assert_eq!(by("电台 B").unwrap().path.unwrap(), radio, "电台流整理好以后还是原来的名字");
        assert!(!hls_raw.exists() && !out.join("radio-stream.mp3.aria2").exists() && !out.join(".captae-tmp").exists());
        assert_eq!(core.lib.count().unwrap(), 2);
        // 最后一轮第 2 项：下次打开才整理好的录像也标成直播；从它转换、剪辑出来的跟着（来源链接一样）
        let a = core.lib.get(by("直播 A").unwrap().asset_id.unwrap()).unwrap().unwrap();
        assert!(a.live && core.lib.get(by("电台 B").unwrap().asset_id.unwrap()).unwrap().unwrap().live);
        let copy = out.join("直播 A 片段.mp4");
        std::fs::copy(&a.path, &copy).unwrap();
        let cid = core.import_file(&copy, Some(a.id), None).await.unwrap();
        let c = core.lib.get(cid).unwrap().unwrap();
        assert!(c.live && c.url == a.url, "直播录像转换出来的也算直播录像：{c:?}");
        assert!(core.lib.find_by_url("https://example.invalid/live/index.m3u8", true).unwrap().is_none(), "录过的直播链接不算下载过了");
        assert!(core.lib.find_by_url("https://radio.example.invalid/stream.mp3", true).unwrap().is_none());
        let mut notices = 0;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, Event::Notice { ref key, .. } if key.starts_with("rec_interrupted")) {
                notices += 1;
            }
        }
        assert_eq!(notices, 2, "每个被中断的录制提示一次放在哪");
    }
    // ---------------------------------------------------------------- 内网地址、socks 代理（1.0 第 1 阶段 C 块）

    /// 一小段真的 MP4（入库前要过 ffprobe 的核对）。没有 ffmpeg / ffprobe 时 None
    fn tiny_mp4(dir: &Path) -> Option<Vec<u8>> {
        let p = dir.join("tiny-src.mp4");
        if !make_media(&["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10", "-t", "1", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-movflags", "+faststart"], &p) || crate::tools::which("ffprobe").is_none() {
            return None;
        }
        std::fs::read(&p).ok()
    }

    fn enc(s: &str) -> String {
        url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
    }

    async fn run_job(core: &Core, req: AddRequest) -> Job {
        let j = core.add(req).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(60), core.wait(j.id)).await.expect("任务 60 秒没结束").unwrap()
    }

    fn blocked(j: &Job) -> bool {
        j.state == JobState::Failed && j.fail.as_ref().is_some_and(|f| f.reason.as_deref() == Some("internal_address"))
    }

    /// 安全扫描 F25：直链的任务还没定好写到哪个文件就停了（这里是下载那一步查出内网地址），移除它时不能删保存位置里原来就有的同名文件
    #[tokio::test]
    async fn removing_a_job_keeps_the_file_that_was_there() {
        use crate::net::test_dns;
        let dir = tempfile::tempdir().unwrap();
        test_dns::set("flip-q.captae.test", &["127.0.0.1"], true);
        // 读取信息时是外网地址，读完就换成内网的
        let app = axum::Router::new().fallback(|| async {
            test_dns::set("flip-q.captae.test", &["127.0.0.1"], false);
            ([("content-type", "video/mp4"), ("accept-ranges", "bytes")], vec![7u8; 4096])
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await });
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open_server(Options { paths, sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner)).await.unwrap();
        core.patch_settings(&serde_json::json!({"proxyMode": "none"})).unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let mine = out.join("holiday.mp4");
        std::fs::write(&mine, b"mine").unwrap();
        let j = run_job(&core, AddRequest { url: format!("http://flip-q.captae.test:{port}/holiday.mp4"), output_dir: Some(out.clone()), ..Default::default() }).await;
        assert!(blocked(&j) && j.phase == Phase::Dl, "要停在下载那一步：{:?} {:?} {:?}", j.state, j.phase, j.fail);
        assert_eq!(j.path, None, "还没定好写到哪，不能先记着同名的");
        core.act(j.id, JobAction::Remove).unwrap();
        assert_eq!(std::fs::read(&mine).unwrap(), b"mine");
    }

    /// S3 第 8.1 节（work/1.0/spikes/s3/scripts/extras.mjs 的 B 项）：只听回环的小服务。
    /// 服务器模式：直接写它的地址、外网地址跳转到它、域名解析到它，三种都拒，小服务一次访问都收不到；
    /// 桌面端模式：直链照旧能下（有人用它下自己 NAS 上的文件）；浏览器插件交来的地址两种模式都拒；设置里的 blockInternal 能改默认
    #[tokio::test]
    async fn internal_addresses_by_mode() {
        use crate::net::{test_dns, testkit};
        use std::sync::atomic::Ordering::SeqCst;
        let dir = tempfile::tempdir().unwrap();
        let Some(mp4) = tiny_mp4(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let (addr, hits) = testkit::local_site(mp4).await;
        let port = addr.port();
        test_dns::set("pub-q.captae.test", &["127.0.0.1"], true);
        test_dns::set("evil-q.captae.test", &["127.0.0.1"], false);
        let secret = format!("http://127.0.0.1:{port}/internal-only.mp4");
        let three = [secret.clone(), format!("http://pub-q.captae.test:{port}/go.mp4?to={}", enc(&secret)), format!("http://evil-q.captae.test:{port}/x.mp4")];
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        let open = |name: &str, server: bool| {
            let paths = Paths::portable(&dir.path().join(name));
            paths.ensure().unwrap();
            let o = Options { paths, sidecar_dir: None, restore: false };
            async move {
                if server {
                    Core::open_server(o, Arc::new(crate::tools::DesktopRunner)).await.unwrap()
                } else {
                    Core::open(o).await.unwrap()
                }
            }
        };

        // ---- 服务器模式：默认拦
        let srv = open("server", true).await;
        assert!(srv.server_mode() && srv.block_internal());
        // aria2c 指到一个不存在的程序：服务器模式下直链不该交给它（它自己跟着跳转走，拦不住）
        srv.patch_settings(&serde_json::json!({"proxyMode": "none", "ffmpegPath": ff, "aria2Path": dir.path().join("no-aria2c").display().to_string()})).unwrap();
        for u in &three {
            let j = run_job(&srv, AddRequest { url: u.clone(), ..Default::default() }).await;
            assert!(blocked(&j), "服务器模式没拒 {u}：{:?} {:?}", j.state, j.fail);
            assert_eq!(j.fail.as_ref().unwrap().code, crate::errors::ErrorCode::Unavailable);
        }
        assert_eq!(hits.load(SeqCst), 0, "被拒的任务一个请求都不该到小服务");
        // 外网的地址（替身）照常能下，用的是自己的下载器
        let j = run_job(&srv, AddRequest { url: format!("http://pub-q.captae.test:{port}/ok.mp4"), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        let n1 = hits.load(SeqCst);
        assert!(n1 > 0);
        // 设置里写了 blockInternal: false（主人自己要下 NAS 上的文件）：不拦
        srv.patch_settings(&serde_json::json!({"blockInternal": false, "aria2Path": ""})).unwrap();
        assert!(!srv.block_internal());

        // ---- 桌面端模式：默认不拦
        let desk = open("desktop", false).await;
        assert!(!desk.server_mode() && !desk.block_internal());
        desk.patch_settings(&serde_json::json!({"proxyMode": "none", "ffmpegPath": ff})).unwrap();
        // aria2 1.36（Ubuntu 22.04 的 apt 版）不认核心库给它的 --no-want-digest-header，直链本来就下不了（HANDOFF 里记着的老问题），那里跳过这一项
        let aria2_ok = crate::tools::which("aria2c").and_then(|p| std::process::Command::new(p).arg("--version").output().ok()).is_some_and(|o| {
            let v = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string();
            let mut n = v.rsplit(' ').next().unwrap_or("").split('.').filter_map(|x| x.parse::<u32>().ok());
            (n.next().unwrap_or(0), n.next().unwrap_or(0)) >= (1, 37)
        });
        if aria2_ok {
            let j = run_job(&desk, AddRequest { url: secret.clone(), ..Default::default() }).await;
            assert_eq!(j.state, JobState::Done, "桌面端下回环地址上的文件应该照旧能下：{:?} {:?}", j.fail, j.log);
            assert!(hits.load(SeqCst) > n1);
        } else {
            eprintln!("没有 aria2c（或者是不认新参数的 1.36），桌面端直链那一项跳过");
        }
        // 浏览器插件交来的（网页给的地址）：桌面端也拒。三种读法、三种标记
        let n2 = hits.load(SeqCst);
        for u in &three {
            for req in [
                AddRequest { url: u.clone(), origin: Some("extension".into()), ..Default::default() },
                AddRequest { url: u.clone(), from_sniff: true, ..Default::default() },
                AddRequest { url: u.clone(), origin: Some("share".into()), web: true, ..Default::default() },
            ] {
                let j = run_job(&desk, req).await;
                assert!(blocked(&j), "桌面端没拒插件交来的 {u}：{:?} {:?}", j.state, j.fail);
            }
        }
        // 服务器模式下插件交来的也拒（哪怕设置里关了默认的拦截）
        let j = run_job(&srv, AddRequest { url: secret.clone(), origin: Some("extension".into()), ..Default::default() }).await;
        assert!(blocked(&j), "{:?}", j.fail);
        assert_eq!(hits.load(SeqCst), n2, "被拒的任务一个请求都不该到小服务");
        // 桌面端设置里写 blockInternal: true：自己粘贴的也拒
        desk.patch_settings(&serde_json::json!({"blockInternal": true})).unwrap();
        let j = run_job(&desk, AddRequest { url: secret.clone(), ..Default::default() }).await;
        assert!(blocked(&j), "{:?}", j.fail);
        assert_eq!(hits.load(SeqCst), n2);
    }

    /// 用 ffmpeg 做一份 3 秒的 M3U8（主列表、分段列表、几个 .ts），放进 `dir/hls/`
    fn tiny_hls(dir: &Path) -> bool {
        let d = dir.join("hls");
        std::fs::create_dir_all(&d).unwrap();
        let ok = make_media(&["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10", "-t", "3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "10", "-f", "hls", "-hls_time", "1", "-hls_list_size", "0", "-hls_segment_filename", &d.join("s%d.ts").display().to_string()], &d.join("v.m3u8"));
        ok && std::fs::write(d.join("master.m3u8"), "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=160x90\nv.m3u8\n").is_ok()
    }

    /// S3 第 8.2 节（extras.mjs 的 C 项）：手动填 socks5 代理时，直链、M3U8、图集都经过代理（代理上有连接记录），不再悄悄直连。
    /// 测试里的域名只有代理那头认得（本机解析不出来），所以直连的话根本下不下来；带用户名密码的代理也走得通，密码不出现在状态、任务记录里
    #[tokio::test]
    async fn socks_proxy_carries_direct_links_and_hls() {
        use crate::net::testkit;
        use std::sync::atomic::Ordering::SeqCst;
        let dir = tempfile::tempdir().unwrap();
        let Some(mp4) = tiny_mp4(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let www = dir.path().join("www");
        std::fs::create_dir_all(&www).unwrap();
        std::fs::write(www.join("clip.mp4"), &mp4).unwrap();
        assert!(tiny_hls(&www));
        for n in ["1.jpg", "2.jpg"] {
            assert!(make_media(&["-f", "lavfi", "-i", "testsrc2=size=64x64:rate=1", "-frames:v", "1"], &www.join(n)));
        }
        let (addr, hits) = testkit::site_dir(www).await;
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        let names = vec![("dl-q.captae.test", addr), ("img-q.captae.test", addr), ("198.51.100.7", addr)];
        let (port, log) = testkit::socks5(None, names.clone()).await;
        let (port_auth, log_auth) = testkit::socks5(Some(("captae", "p@ss:w0rd")), names).await;
        let through = |log: &std::sync::Arc<Mutex<Vec<String>>>, host: &str| log.lock().unwrap().iter().filter(|l| l.starts_with(&format!("CONNECT {host}:"))).count();

        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        // 1. socks5h（代理那头解析域名）：直链
        core.patch_settings(&serde_json::json!({"proxyMode": "manual", "proxyUrl": format!("socks5h://127.0.0.1:{port}"), "ffmpegPath": ff})).unwrap();
        let j = run_job(&core, AddRequest { url: "http://dl-q.captae.test/clip.mp4".into(), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "socks5h 下直链没下成：{:?} {:?}", j.fail, j.log);
        assert!(through(&log, "dl-q.captae.test") > 0, "直链没经过代理：{:?}", log.lock().unwrap());
        assert!(j.log.iter().any(|l| l.1.contains("socks")), "任务记录里要说一句换了下载器：{:?}", j.log);
        // 2. M3U8：主列表、分段列表、每一段都经过代理
        let before = through(&log, "dl-q.captae.test");
        let n0 = hits.load(SeqCst);
        let j = run_job(&core, AddRequest { url: "http://dl-q.captae.test/hls/master.m3u8".into(), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "socks5h 下 M3U8 没下成：{:?} {:?}", j.fail, j.log);
        assert!(hits.load(SeqCst) - n0 >= 5, "主列表、分段列表、3 段");
        assert!(through(&log, "dl-q.captae.test") > before, "M3U8 没经过代理");
        // 2.5 图集：每一张都经过代理（用的是同一个客户端，engine/gallery.rs）。图放在另一个名字下：同一个名字的连接会被接着用，代理上看不出新的记录
        let img = |n: &str| crate::engine::gallery::Item { url: format!("http://img-q.captae.test/{n}"), alt: None, live: None };
        let g = crate::engine::gallery::Gallery { title: "t".into(), author: None, page: "http://img-q.captae.test/post".into(), site: "小红书".into(), referer: "http://img-q.captae.test/".into(), items: vec![img("1.jpg"), img("2.jpg")] };
        let env = crate::engine::gallery::Env { http: core.http(), jar: login::Auth::default().jar(), tools: core.toolbox() };
        let pics = dir.path().join("pics");
        std::fs::create_dir_all(&pics).unwrap();
        let n0 = hits.load(SeqCst);
        let got = crate::engine::gallery::download(&env, &g, &pics, |_, _, _| {}).await;
        assert!(got.iter().all(|x| x.is_some()), "socks5h 下图集没下全");
        assert_eq!(hits.load(SeqCst) - n0, 2);
        assert!(through(&log, "img-q.captae.test") > 0, "图集没经过代理：{:?}", log.lock().unwrap());
        // 3. socks5（本机解析域名，这里用写明 IP 的地址）
        core.patch_settings(&serde_json::json!({"proxyUrl": format!("socks5://127.0.0.1:{port}")})).unwrap();
        let j = run_job(&core, AddRequest { url: "http://198.51.100.7/clip.mp4".into(), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "socks5 下直链没下成：{:?} {:?}", j.fail, j.log);
        assert!(through(&log, "198.51.100.7") > 0);
        // 4. 带用户名密码（密码里有 @ 和 :，要写成百分号编码）
        let with_pass = format!("socks5h://captae:p%40ss%3Aw0rd@127.0.0.1:{port_auth}");
        core.patch_settings(&serde_json::json!({"proxyUrl": with_pass})).unwrap();
        let j = run_job(&core, AddRequest { url: "http://dl-q.captae.test/clip.mp4".into(), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "带密码的 socks5h 下直链没下成：{:?} {:?} 代理：{:?}", j.fail, j.log, log_auth.lock().unwrap());
        assert!(through(&log_auth, "dl-q.captae.test") > 0);
        assert!(!log_auth.lock().unwrap().iter().any(|l| l.starts_with("AUTH-FAIL")));
        let shown = format!("{:?} {}", j.log, crate::net::status(&core.settings()));
        assert!(!shown.contains("p%40ss") && !shown.contains("p@ss") && !shown.contains("w0rd"), "密码露出来了：{shown}");
        // 5. 密码不对：下不成，不会绕过代理直连
        let n1 = hits.load(SeqCst);
        core.patch_settings(&serde_json::json!({"proxyUrl": format!("socks5h://captae:wrong@127.0.0.1:{port_auth}")})).unwrap();
        let j = run_job(&core, AddRequest { url: "http://dl-q.captae.test/clip.mp4".into(), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Failed);
        assert_eq!(hits.load(SeqCst), n1, "代理认证没过时不该直连");
        assert!(log_auth.lock().unwrap().iter().any(|l| l.starts_with("AUTH-FAIL")));
        let raw = format!("{:?} {:?}", j.fail, j.log);
        assert!(!raw.contains("wrong@"), "失败的原文里不该有代理密码：{raw}");
    }
    /// socks 代理下 yt-dlp 会让 ffmpeg 自己去读网络地址的两步（录 M3U8 的直播、只下一段）：ffmpeg 不支持 socks、给了也是直连，
    /// 所以明说这一步做不了，yt-dlp 的下载不启动；换成 http 代理照常开始
    #[cfg(unix)]
    #[tokio::test]
    async fn socks_steps_that_need_ffmpeg_say_so() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let (live, live_pid) = fake_live_ytdlp(dir.path(), "exit 0");
        // 点播的假 yt-dlp：读取时给一个 60 秒的视频；下载时只记下自己被启动了
        let vod = dir.path().join("yt-dlp-vod");
        let vod_ran = dir.path().join("vod.ran");
        let info = r#"{"id":"v1","title":"点播测试","ext":"mp4","duration":60,"protocol":"https","url":"https://example.invalid/v.mp4","formats":[{"format_id":"h","url":"https://example.invalid/v.mp4","ext":"mp4","protocol":"https","vcodec":"avc1","acodec":"mp4a","width":640,"height":360}]}"#;
        crate::tools::testkit::write_script(&vod, &format!("#!/bin/sh\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{info}'; exit 0; fi; done\necho ran > '{}'\nexit 1\n", vod_ran.display()));
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let socks = serde_json::json!({"proxyMode": "manual", "proxyUrl": "socks5h://127.0.0.1:9"});
        let no_socks = |j: &Job| j.state == JobState::Failed && j.fail.as_ref().is_some_and(|f| f.reason.as_deref() == Some("socks_proxy") && f.code == crate::errors::ErrorCode::Unsupported);

        // 录直播（M3U8）
        core.patch_settings(&socks).unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": live.display().to_string()})).unwrap();
        let j = run_job(&core, AddRequest { url: "https://example.com/live/9".into(), record_live: true, output_dir: Some(out.clone()), ..Default::default() }).await;
        assert!(no_socks(&j), "{:?} {:?}", j.fail, j.log);
        assert!(j.fail.as_ref().unwrap().message.contains("socks"), "{:?}", j.fail);
        assert!(!live_pid.exists(), "录制不该启动");

        // 只下一段
        core.patch_settings(&serde_json::json!({"ytdlpPath": vod.display().to_string()})).unwrap();
        let j = run_job(&core, AddRequest { url: "https://example.com/watch/1".into(), section: Some(Section { start: 5.0, end: Some(10.0), precise: false }), output_dir: Some(out.clone()), ..Default::default() }).await;
        assert!(no_socks(&j), "{:?} {:?}", j.fail, j.log);
        assert!(!vod_ran.exists(), "下载不该启动");
        // 不只下一段的照常交给 yt-dlp（它自己认 socks）
        let j = run_job(&core, AddRequest { url: "https://example.com/watch/2".into(), output_dir: Some(out.clone()), ..Default::default() }).await;
        assert!(vod_ran.exists() && !no_socks(&j), "{:?}", j.fail);

        // http 代理：只下一段照常开始
        std::fs::remove_file(&vod_ran).unwrap();
        core.patch_settings(&serde_json::json!({"proxyUrl": "http://127.0.0.1:9"})).unwrap();
        let j = run_job(&core, AddRequest { url: "https://example.com/watch/3".into(), section: Some(Section { start: 5.0, end: Some(10.0), precise: false }), output_dir: Some(out.clone()), ..Default::default() }).await;
        assert!(vod_ran.exists() && !no_socks(&j), "{:?}", j.fail);
    }

    /// 「每次下载都问我存到哪」：只有桌面端问、只问用户自己点的；没选之前不开始，选好了存过去；重开还停着；失败了能单独换
    #[tokio::test]
    async fn asks_where_to_save() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let core = offline_core(dir.path()).await;
        let mut rx = core.subscribe();
        let mut asked = move || {
            let mut v = vec![];
            while let Ok(ev) = rx.try_recv() {
                if let Event::AskDir { ids, new } = ev {
                    v.push((ids, new));
                }
            }
            v
        };
        let req = |n: u32, origin: &str| AddRequest { url: format!("https://example.com/watch/{n}"), origin: Some(origin.into()), ..Default::default() };
        let waiting = |id: JobId| core.job(id).is_some_and(|j| j.ask_dir && j.state == JobState::Pause);

        // 没有人能弹窗口（命令行、服务器）：开着设置也照常下
        core.patch_settings(&serde_json::json!({"askDir": true})).unwrap();
        assert!(!core.add(req(1, "ui")).unwrap().ask_dir);
        core.set_asks_dir(true);
        // 没有人在窗口前面等着选的、自己说了存到哪的：不问
        for o in ["subs", "agent:claude", "remote:iPhone", "share", "api"] {
            assert!(!core.add(req(2, o)).unwrap().ask_dir, "{o}");
        }
        assert!(!core.add(AddRequest { output_dir: Some(a.clone()), ..req(3, "ui") }).unwrap().ask_dir);
        assert!(asked().is_empty());

        // 用户自己点的：停着等，调度器不碰它；点「继续」「马上开始」是再问一次
        let ids: Vec<JobId> = ["ui", "extension", "clipboard"].into_iter().map(|o| core.add(req(4, o)).unwrap().id).collect();
        assert_eq!(asked(), ids.iter().map(|i| (vec![*i], true)).collect::<Vec<_>>());
        core.schedule_once();
        core.act(ids[0], JobAction::Resume).unwrap();
        core.act(ids[1], JobAction::Now).unwrap();
        assert_eq!(asked(), [(vec![ids[0]], false), (vec![ids[1]], false)]);
        assert!(ids.iter().all(|i| waiting(*i)));

        // 从哪个文件夹打开：平时存的地方 → 上次选的；上次选的不在了就退回去
        assert_eq!(core.ask_dir_start(ids[0]), core.paths.movies);
        core.patch_settings(&serde_json::json!({"askDirLast": b})).unwrap();
        assert_eq!(core.ask_dir_start(ids[0]), b);
        core.patch_settings(&serde_json::json!({"askDirLast": dir.path().join("gone")})).unwrap();
        assert_eq!(core.ask_dir_start(ids[0]), core.paths.movies);

        // 选了不存在的文件夹：不动
        assert!(core.set_job_dir(&ids, &dir.path().join("gone")).is_err());
        assert!(ids.iter().all(|i| waiting(*i)));
        // 选好了：两个一起存过去、开始（这里没有 yt-dlp，马上失败）。第三个还等着，列表里已经拿掉的跳过
        core.set_job_dir(&[ids[0], ids[1], 9999], &a).unwrap();
        for i in &ids[..2] {
            let j = core.wait(*i).await.unwrap();
            assert!(!j.ask_dir && j.state == JobState::Failed);
            assert_eq!((j.out_dir.as_deref(), j.req.output_dir.as_deref()), (Some(a.as_path()), Some(a.as_path())));
        }
        assert!(waiting(ids[2]));
        // 重试还存到选好的地方，不再问；「换保存位置」换过去再重试
        core.act(ids[0], JobAction::Retry).unwrap();
        assert_eq!(core.wait(ids[0]).await.unwrap().out_dir.as_deref(), Some(a.as_path()));
        core.set_job_dir(&ids[..1], &b).unwrap();
        let j = core.wait(ids[0]).await.unwrap();
        assert_eq!((j.state, j.req.output_dir.as_deref()), (JobState::Failed, Some(b.as_path())));
        assert!(asked().is_empty());
    }

    /// 还没选存到哪就退出：重开以后照旧停着等，不自己开始；选过的记得选了哪
    #[tokio::test]
    async fn asking_where_to_save_survives_restart() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let open = || Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: true });
        let core = open().await.unwrap();
        core.patch_settings(&serde_json::json!({"askDir": true, "ytdlpPath": dir.path().join("none").display().to_string(), "autoUpdate": false})).unwrap();
        core.set_asks_dir(true);
        let (x, y) = (core.add(AddRequest { url: "https://example.com/watch/1".into(), ..Default::default() }).unwrap().id, core.add(AddRequest { url: "https://example.com/watch/2".into(), ..Default::default() }).unwrap().id);
        core.set_job_dir(&[y], dir.path()).unwrap();
        core.wait(y).await.unwrap();
        assert!(core.job(x).unwrap().ask_dir);
        drop(core);

        let core = open().await.unwrap();
        core.set_asks_dir(true);
        core.schedule_once();
        let find = |u: &str| core.jobs().into_iter().find(|j| j.url.ends_with(u)).unwrap();
        let j = find("/1");
        assert!(j.ask_dir && j.state == JobState::Pause && j.out_dir.is_none(), "{:?}", j.state);
        assert_eq!(find("/2").out_dir.as_deref(), Some(dir.path()));
        core.set_job_dir(&[j.id], dir.path()).unwrap();
        assert_eq!(core.wait(j.id).await.unwrap().state, JobState::Failed, "选好以后接着开始");
    }

    // ---------------------------------------------------------------- 2026-10 安全扫描里的几条（F1、F5、F7 / F9、F13 / F14）

    /// 不联网的 Core：yt-dlp 指到一个不存在的程序，加进去的任务马上失败，不会真去读网站
    async fn offline_core(dir: &Path) -> Core {
        let paths = Paths::portable(dir);
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"proxyMode": "none", "ytdlpPath": dir.join("no-yt-dlp").display().to_string()})).unwrap();
        core
    }

    /// F7、F9：AI 助手的 download（和 preset_run 带 url）不能用用户没许 AI 用的预设；查在 `Core::add` 里，哪条路进来的 agent 请求都管到。
    /// 不存在的和不许用的回同一句话，试不出有哪些预设。界面、命令行照旧能用
    #[tokio::test]
    async fn agent_cannot_use_withheld_presets() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let withheld = core.presets().into_iter().find(|p| !p.agent).expect("默认预设里有一个不许 AI 用的").name;
        let allowed = core.presets().into_iter().find(|p| p.agent).unwrap().name;
        let url = "https://example.com/watch/1";
        let agent = |preset: &str| AddRequest { url: url.into(), preset: Some(preset.into()), origin: Some("agent:claude".into()), ..Default::default() };
        let e1 = core.add(agent(&withheld)).unwrap_err().to_string();
        assert!(e1.starts_with("PRESET_NOT_FOUND: "), "{e1}");
        let e2 = core.add(agent("没有这个预设")).unwrap_err().to_string();
        assert_eq!(e1.replace(&withheld, "X"), e2.replace("没有这个预设", "X"), "不存在的和不许用的要回同一句话");
        assert!(core.jobs().is_empty(), "被拒的不该进队列");
        // 经工具调用进来的两条路
        for (tool, args) in [("download", serde_json::json!({"url": url, "preset": withheld, "wait": false})), ("preset_run", serde_json::json!({"url": url, "name": withheld}))] {
            let e = crate::agent::call(&core, "claude", tool, args).await.unwrap_err().to_string();
            assert!(e.starts_with("PRESET_NOT_FOUND: "), "{tool}: {e}");
            assert_eq!(e, e1, "{tool}");
        }
        assert!(core.jobs().is_empty());
        // 许 AI 用的预设、用户自己在界面上用不许 AI 用的预设：照旧
        for req in [agent(&allowed), AddRequest { url: url.into(), preset: Some(withheld.clone()), origin: Some("ui".into()), ..Default::default() }, AddRequest { url: url.into(), preset: Some(withheld.clone()), ..Default::default() }] {
            let j = core.add(req).unwrap();
            let _ = core.act(j.id, JobAction::Cancel);
        }
    }

    /// F1：格式、清晰度只收认得的（原来照原样拼进任务的格式那一栏）
    #[tokio::test]
    async fn add_checks_format_and_quality() {
        let dir = tempfile::tempdir().unwrap();
        let core = offline_core(dir.path()).await;
        let url = "https://example.com/watch/1";
        let req = |format: Option<&str>, quality: Option<&str>| AddRequest { url: url.into(), format: format.map(str::to_string), quality: quality.map(str::to_string), origin: Some("agent:x".into()), ..Default::default() };
        let long = "1".repeat(40);
        for (f, q) in [(Some("<img src=x onerror=alert(1)>"), None), (Some("MP4<b>"), None), (Some("exe"), None), (None, Some("<svg/onload=1>")), (None, Some("1080p<i>")), (None, Some(long.as_str())), (Some("MP4"), Some("最高"))] {
            assert!(core.add(req(f, q)).is_err(), "没拒 {f:?} {q:?}");
        }
        assert!(core.jobs().is_empty());
        for (f, q) in [(None, None), (Some("MP4"), Some("1080p")), (Some("mp4"), Some("720P")), (Some("WebM"), Some("最高可用")), (Some("MKV"), Some("2160p")), (Some("保持原格式"), Some("")), (Some("ProRes 422"), Some("4K")), (Some("MP3"), Some("800 kbps")), (Some("AAC"), None), (Some("FLAC"), Some("1080"))] {
            let j = core.add(req(f, q)).unwrap_or_else(|e| panic!("不该拒 {f:?} {q:?}：{e}"));
            assert!(!j.fmt.contains('<'), "{}", j.fmt);
            let _ = core.act(j.id, JobAction::Cancel);
        }
        // 预设步骤里写的清晰度也过同一道
        let mut ps = core.presets();
        ps.push(Preset { name: "怪预设".into(), steps: vec!["下载 <b>1080p</b>".into()], agent: true, dir: None });
        core.set_presets(ps).unwrap();
        assert!(core.add(AddRequest { url: url.into(), preset: Some("怪预设".into()), ..Default::default() }).is_err());
    }

    /// F5：「播放」只打开素材库里的、保存位置下面的媒体和文档；别的路径、别的类型（服务器起的 .hta、.command、.app）不交给系统默认程序
    #[tokio::test]
    async fn open_only_library_media() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let core = offline_core(&root.join("home")).await;
        let movies = core.paths.movies.clone();
        let put = |p: PathBuf| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let asset = |kind: &str, p: &Path| core.lib.add(&NewAsset { kind: kind.into(), title: "t".into(), path: p.to_path_buf(), ..Default::default() }).unwrap();
        // 保存位置下面的媒体、字幕、文字稿：能开
        for n in ["a.mp4", "b.MP3", "c.jpg", "d.srt", "e.txt", "sub/f.mkv"] {
            let p = put(movies.join(n));
            assert_eq!(core.openable(&p).unwrap_or_else(|e| panic!("{n}：{e}")), p);
        }
        // 保存位置下面、但不是媒体：不开
        for n in ["trailer.hta", "run.command", "x.exe", "y.jar", "z.sh", "noext", "w.mp4.lnk", "page.html", "q.desktop"] {
            let p = put(movies.join(n));
            assert!(core.openable(&p).is_err(), "{n} 不该能打开");
        }
        std::fs::create_dir_all(movies.join("Evil.app")).unwrap();
        assert!(core.openable(&movies.join("Evil.app")).is_err(), "文件夹（macOS 的 .app）不该能打开");
        assert!(core.openable(&movies).is_err());
        // 别处的文件：不在素材库里不开，进了素材库才开
        let out = put(root.join("elsewhere/clip.mp4"));
        assert!(core.openable(&out).is_err());
        assert!(core.openable(Path::new("/etc/passwd")).is_err() && core.openable(&root.join("nope.mp4")).is_err());
        asset("video", &out);
        assert_eq!(core.openable(&out).unwrap(), out);
        // 素材库里记着、可是类型不对的（旧版本下到的 .hta）：不开
        let bad = put(root.join("elsewhere/old.hta"));
        asset("video", &bad);
        assert!(core.openable(&bad).is_err());
        // 符号链接按它指到的真文件算
        #[cfg(unix)]
        {
            let secret = put(root.join("elsewhere/secret.mp4"));
            let script = put(root.join("elsewhere/run.sh"));
            std::os::unix::fs::symlink(&secret, movies.join("link1.mp4")).unwrap();
            std::os::unix::fs::symlink(&script, movies.join("link2.mp4")).unwrap();
            assert!(core.openable(&movies.join("link1.mp4")).is_err(), "指到保存位置外面、不在素材库里的文件");
            assert!(core.openable(&movies.join("link2.mp4")).is_err());
        }
        // 存下的网页（素材库里的 page）、复刻整站里的定格版：能开；别的 .html 不开
        let page = put(core.paths.documents.join("存下的网页.html"));
        asset("page", &page);
        assert_eq!(core.openable(&page).unwrap(), page);
        let site = core.paths.documents.join("站点 2026-12-03");
        let snap = put(site.join("snapshots/p01.html"));
        let js = put(site.join("files/ex.com/app.js"));
        asset("site", &site);
        assert_eq!(core.openable(&snap).unwrap(), snap);
        assert!(core.openable(&js).is_err());
    }

    /// F13、F14：M3U8 的分片目录原来按链接的 FNV-1a 哈希命名（构造得出同名的另一条链接），目录里已有的 `NNNNN.seg` 一律当成自己下好的。
    /// 这里直接在旧名字的目录里放几片假的：改之前它们被当成下好的分片拼进成品（成品是坏的），改之后不认、旧目录删掉、照常下完
    #[tokio::test]
    async fn planted_segments_are_not_reused() {
        use crate::net::testkit;
        let dir = tempfile::tempdir().unwrap();
        let www = dir.path().join("www");
        std::fs::create_dir_all(&www).unwrap();
        if !tiny_hls(&www) || crate::tools::which("ffprobe").is_none() {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        }
        let (addr, hits) = testkit::site_dir(www).await;
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"proxyMode": "none", "ffmpegPath": crate::tools::which("ffmpeg").unwrap().display().to_string()})).unwrap();
        let media = format!("http://{addr}/hls/v.m3u8");
        let legacy = paths.work.join(format!("hls-{}", crate::util::url_key(&media)));
        std::fs::create_dir_all(legacy.join("v")).unwrap();
        for i in 0..3 {
            std::fs::write(legacy.join("v").join(format!("{i:05}.seg")), b"planted by another job").unwrap();
        }
        let j = run_job(&core, AddRequest { url: format!("http://{addr}/hls/master.m3u8"), ..Default::default() }).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(hits.load(std::sync::atomic::Ordering::SeqCst) >= 5, "3 个分片都该真的去下");
        assert!(!legacy.exists(), "旧名字的目录不再用，删掉");
    }
}
