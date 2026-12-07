//! 简单剪辑（1.0 第 2 阶段）：读写剪辑方案、按方案导出，时间轴要的关键帧、小图、波形。
//! 桌面端的 Tauri 命令（`apps/desktop/src-tauri/src/edit_cmds.rs`）和 `captae-api` 调的是这里的同一批函数。
//!
//! 时间轴的三样数据都按需生成、缓存在缩略图目录里（文件名带素材编号和文件的修改时间，文件换了缓存自然作废，和原来的胶片条一样）：
//! - 关键帧：`keys/<素材>-<修改时间>.json`，整条读一次；
//! - 小图：`strip/<素材>-<修改时间>-t<每张隔多少毫秒>/<第几张>.jpg`，要到哪张取哪张；
//! - 波形：`wave/<素材>-<修改时间>-r<一秒几个>.bin`，整条算一次，要哪一段从里面取。
//! 30 天没动过的缓存，每次打开 Captae 以后第一次用到时清一遍。

use super::asset_path;
use crate::edl::{self, Edl};
use crate::edl_export::{self, ExportOpts};
use crate::timeline;
use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/* ---------------- 剪辑方案 ---------------- */

/// `edl_get`：这条素材的剪辑方案；没存过回默认的（没有段、留白 0.3 秒）
pub fn edl_get(core: &Core, id: i64) -> Result<Edl> {
    edl::get(core, id)
}

/// `edl_set`：存这条素材的剪辑方案（校验：段在片长以内、起点小于终点、段数有上限），回存下的那一份
pub fn edl_set(core: &Core, id: i64, e: Edl) -> Result<Edl> {
    edl::set(core, id, e)
}

/// `task_export_edl`：按存着的剪辑方案导出。后台任务（kind = export，进度挂在这条素材上，`step` 是第几段 / 共几段，能取消），
/// 做完把结果放进素材库、挂在原素材下面，标成「不是整个视频」。
/// 回 `{assetId, assetIds, path, paths, files, secs, ranges}`：拼成一条时一个文件，各自导出时一段一个；
/// `ranges` 是每段实际剪的 [起, 止]（无损时起点是关键帧）
pub async fn export_edl(core: &Core, id: i64, opts: ExportOpts) -> Result<Value> {
    export_edl_as(core, core.new_task_id(), id, opts).await
}

/// 同 [`export_edl`]，任务编号由调用方先拿好（`Core::new_task_id`）：给手机的接口要先把编号回过去，导出在后台接着做（1.0 第 4 阶段加的）
pub async fn export_edl_as(core: &Core, task: u64, id: i64, opts: ExportOpts) -> Result<Value> {
    let (a, p) = asset_path(core, id)?;
    // 存的时候校验过；文件后来换成短的了（修改过、重新下载）这里再过一遍
    let plan = edl::get(core, id)?.checked(edl::duration_of(&a)?)?;
    let segs: Vec<edl::Segment> = match opts.only {
        Some(one) => plan.segments.iter().filter(|s| s.id == one).cloned().collect(),
        None => plan.segments.clone(),
    };
    if segs.is_empty() {
        bail!(if opts.only.is_some() { tr!("这一段已经不在剪辑方案里了") } else { tr!("还没有标出要留的片段") });
    }
    // 无损：先把关键帧表拿到手（时间轴多半已经读过，有缓存）。读不出来不拦着，交给 ffmpeg 自己往前找关键帧
    let keys = if opts.lossless && a.kind == "video" { all_keyframes(core, id, &p).await.map(|k| k.to_vec()).unwrap_or_default() } else { vec![] };
    let n = segs.len();
    let title = if n > 1 { tr!("导出「{title}」的 {n} 段", title = a.title, n = n) } else { tr!("{title} 片段", title = a.title) };
    let c2 = core.clone();
    let out = core
        .run_task_as(task, "export", title, Some(id), |rep| async move {
            let mut at = 0;
            let r = edl_export::export(&c2, &p, &segs, &opts, &keys, |s| {
                if s.seg != at {
                    at = s.seg;
                    let note = if s.n > 1 { tr!("正在导出第 {k} 段，共 {n} 段", k = s.seg, n = s.n) } else { tr!("正在导出") };
                    rep.step(s.seg as u32, s.n as u32, note);
                }
                rep.pct(s.p);
            })
            .await?;
            Ok(serde_json::to_value(r)?)
        })
        .await?;
    let files: Vec<PathBuf> = serde_json::from_value(out["files"].clone())?;
    let mut ids = vec![];
    for f in &files {
        let nid = core.import_file(f, Some(id), None).await?;
        core.lib.mark_clip(nid)?;
        ids.push(nid);
    }
    core.emit_library();
    Ok(json!({"assetId": ids.first(), "assetIds": ids, "path": files.first(), "paths": files, "files": files.len(), "secs": out["secs"], "ranges": out["ranges"]}))
}

/* ---------------- 缓存目录 ---------------- */

/// 文件修改时间（秒），用来让缓存跟着文件变（同 `ops::library` 的胶片条）
fn stamp(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// 时间轴的缓存留多久：这么久没动过的清掉（要用时再生成）
const CACHE_DAYS: u64 = 30;

/// 清一遍旧缓存（`strip/`、`wave/`、`keys/` 下面一层）。每次打开 Captae 只清一次，放到别的线程上做
fn sweep_once(core: &Core) {
    static DONE: std::sync::Once = std::sync::Once::new();
    let thumbs = core.paths.thumbs.clone();
    DONE.call_once(move || {
        std::thread::spawn(move || sweep(&thumbs, std::time::Duration::from_secs(CACHE_DAYS * 86_400)));
    });
}

fn sweep(thumbs: &Path, older: std::time::Duration) {
    for sub in ["strip", "wave", "keys"] {
        let Ok(rd) = std::fs::read_dir(thumbs.join(sub)) else { continue };
        for e in rd.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > older);
            if old {
                let p = e.path();
                let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            }
        }
    }
}

/* ---------------- 关键帧 ---------------- */

/// `library_keyframes` 的结果：`keys` 是关键帧的时间（秒，升序），`total` 是这条片子一共多少个。
/// `keys.len() < total` 说明只给了一部分（`from`–`to` 这一截，两头各多带一个），要别的再按范围要
#[derive(Debug, Clone, Serialize)]
pub struct Keyframes {
    pub keys: Vec<f64>,
    pub total: usize,
    pub from: f64,
    pub to: f64,
}

/// 不带范围时一次最多给多少个关键帧（两秒一个的话是 11 个小时）；再多的按范围要
pub const KEYS_AT_ONCE: usize = 20_000;

/// 同一时间只读一条素材的关键帧、只算一条的波形：时间轴刚打开时几个请求一起来，不重复读同一个文件
static BUILD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// 最近用过的一份关键帧表（按缓存文件认）：按范围一截截要、导出时再要，不用每次读文件
static LAST_KEYS: Mutex<Option<(PathBuf, Arc<Vec<f64>>)>> = Mutex::new(None);

/// 整条的关键帧表：内存里有就用，其次读缓存文件，都没有才让 ffprobe 读一遍
async fn all_keyframes(core: &Core, id: i64, src: &Path) -> Result<Arc<Vec<f64>>> {
    sweep_once(core);
    let cache = core.paths.thumbs.join("keys").join(format!("{id}-{}.json", stamp(src)));
    let hit = |c: &Path| LAST_KEYS.lock().unwrap().as_ref().filter(|(p, _)| p == c).map(|(_, k)| k.clone());
    if let Some(k) = hit(&cache) {
        return Ok(k);
    }
    let _one = BUILD.lock().await;
    if let Some(k) = hit(&cache) {
        return Ok(k);
    }
    let keys = match std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Vec<f64>>(&b).ok()) {
        Some(k) => k,
        None => {
            let t0 = std::time::Instant::now();
            let k = timeline::probe_keyframes(&core.toolbox(), src).await?;
            tracing::info!("读关键帧：素材 {id}，{} 个，用了 {} 毫秒", k.len(), t0.elapsed().as_millis());
            if let Some(d) = cache.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(&cache, serde_json::to_vec(&k).unwrap_or_default());
            k
        }
    };
    let keys = Arc::new(keys);
    *LAST_KEYS.lock().unwrap() = Some((cache, keys.clone()));
    Ok(keys)
}

/// `library_keyframes`：关键帧的位置。不带范围：整条的（太多时只给前 [`KEYS_AT_ONCE`] 个）；带 `from` / `to`：这一截里的，
/// 两头各多带一个（起点吸到「前面最近的关键帧」时用得上）。只有声音的文件没有关键帧，回空的
pub async fn keyframes(core: &Core, id: i64, from: Option<f64>, to: Option<f64>) -> Result<Keyframes> {
    let (a, p) = asset_path(core, id)?;
    let dur = a.duration.unwrap_or(0.0);
    if a.kind != "video" {
        return Ok(Keyframes { keys: vec![], total: 0, from: 0.0, to: dur });
    }
    // 对象存储：先把文件取回临时盘（本地卷什么都不做）
    let _held = core.hold(&p).await?;
    let all = all_keyframes(core, id, &p).await?;
    Ok(keys_window(&all, from, to, dur, KEYS_AT_ONCE))
}

fn keys_window(all: &[f64], from: Option<f64>, to: Option<f64>, dur: f64, at_once: usize) -> Keyframes {
    let total = all.len();
    if from.is_none() && to.is_none() {
        if total <= at_once {
            return Keyframes { keys: all.to_vec(), total, from: 0.0, to: dur };
        }
        return Keyframes { keys: all[..at_once].to_vec(), total, from: 0.0, to: all[at_once - 1] };
    }
    let (from, to) = (from.unwrap_or(0.0).max(0.0), to.unwrap_or(dur.max(all.last().copied().unwrap_or(0.0))));
    // 这一截里的，往前、往后各多带一个；一次还是不超过 at_once 个
    let a = all.partition_point(|k| *k < from).saturating_sub(1);
    let b = (all.partition_point(|k| *k <= to) + 1).min(total).min(a + at_once);
    let keys = all[a..b.max(a)].to_vec();
    let end = if b < total { keys.last().copied().unwrap_or(to).max(to.min(all[b])) } else { to };
    Keyframes { keys, total, from, to: end }
}

/* ---------------- 小图 ---------------- */

/// 同时最多起几个 ffmpeg 取小图（时间轴一屏十几张，放大、挪动时一批批来）
const GRABS: usize = 4;
static GRAB: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(GRABS);

/// 每条「谁在要」现在的请求号：同一个 lane 来了新的请求，旧请求里还没开始取的就不取了（时间轴已经滚走了）
static LANES: Mutex<Option<HashMap<(i64, String), u64>>> = Mutex::new(None);
static LANE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn lane_start(id: i64, lane: &str) -> u64 {
    let seq = LANE_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let mut g = LANES.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    // 页面没来得及说「不要了」就关掉时会留下几条，攒多了整个清掉（正在取的那几批当成被取消，页面会再要）
    if m.len() > 512 {
        m.clear();
    }
    m.insert((id, lane.to_string()), seq);
    seq
}

fn lane_stop(id: i64, lane: &str) {
    if let Some(m) = LANES.lock().unwrap().as_mut() {
        m.remove(&(id, lane.to_string()));
    }
}

fn lane_live(id: i64, lane: &str, seq: u64) -> bool {
    LANES.lock().unwrap().as_ref().and_then(|m| m.get(&(id, lane.to_string())).copied()) == Some(seq)
}

/// `library_frames_at`：时间轴的胶片条：`[from, to]` 这一段里均匀的 `n` 张小图（默认 12，最多 40），回 n 个文件路径（照时间先后）。
/// 按缩放分级（`timeline::TIERS`），每一级的小图位置是固定的，取过的直接用。
/// `lane`：谁在要（页面上每条时间轴一个名字）。同一个 lane 又来了新的请求，上一次里还没开始取的不再取，上一次回 `CANCELLED`；
/// `n = 0` 只是说「这个 lane 不要了」。不带 lane 的请求不会被别人取消
pub async fn frames_at(core: &Core, id: i64, from: Option<f64>, to: Option<f64>, n: Option<usize>, lane: Option<String>) -> Result<Vec<PathBuf>> {
    if n == Some(0) {
        if let Some(l) = &lane {
            lane_stop(id, l);
        }
        return Ok(vec![]);
    }
    let (a, p) = asset_path(core, id)?;
    if a.kind != "video" {
        bail!(tr!("只有视频有画面"));
    }
    let dur = a.duration.filter(|d| *d > 0.0).ok_or_else(|| anyhow!(tr!("不知道这个视频有多长")))?;
    // 对象存储：先把文件取回临时盘（本地卷什么都不做）
    let _held = core.hold(&p).await?;
    sweep_once(core);
    let n = n.unwrap_or(12).clamp(1, timeline::MAX_FRAMES_AT);
    // 不是数的（手机接口的查询串里能写 from=NaN）当成没给：NaN 进了 clamp 的下界会 panic
    let from = from.filter(|x| x.is_finite()).unwrap_or(0.0).clamp(0.0, dur);
    let to = to.filter(|x| x.is_finite()).unwrap_or(dur).clamp(from, dur);
    let tier = timeline::tier_for(to - from, n);
    let slots = timeline::frame_slots(from, to, n, tier);
    let dir = core.paths.thumbs.join("strip").join(format!("{id}-{}-t{}", stamp(&p), (tier * 1000.0).round() as u64));
    tokio::fs::create_dir_all(&dir).await?;
    let seq = lane.as_deref().map(|l| lane_start(id, l));
    let live = || match (&lane, seq) {
        (Some(l), Some(s)) => lane_live(id, l, s),
        _ => true,
    };
    let tools = core.toolbox();
    let want: BTreeSet<u64> = slots.iter().copied().collect();
    let jobs = want.iter().map(|idx| {
        let out = dir.join(format!("{idx}.jpg"));
        let (tools, p, live) = (&tools, &p, &live);
        async move {
            if out.exists() {
                return (*idx, Some(out));
            }
            if !live() {
                return (*idx, None);
            }
            let Ok(_permit) = GRAB.acquire().await else { return (*idx, None) };
            // 等名额的时候别的请求可能已经取好了这一张，或者这一批已经不要了
            if out.exists() {
                return (*idx, Some(out));
            }
            if !live() {
                return (*idx, None);
            }
            let ok = timeline::grab_frame(tools, p, timeline::frame_time(*idx, tier, dur), tier, &out).await.is_ok();
            (*idx, ok.then_some(out))
        }
    });
    let got: HashMap<u64, PathBuf> = futures_util::future::join_all(jobs).await.into_iter().filter_map(|(k, v)| v.map(|v| (k, v))).collect();
    if !live() {
        bail!(crate::tasks::CANCELLED);
    }
    if got.is_empty() {
        bail!(tr!("没能从视频里取出画面"));
    }
    // 个别没取出来的（片尾、坏帧）用离它最近的一张顶上，返回的还是 n 张
    let have: Vec<u64> = got.keys().copied().collect();
    Ok(slots.iter().map(|s| got.get(s).cloned().unwrap_or_else(|| got[have.iter().min_by_key(|h| h.abs_diff(*s)).unwrap()].clone())).collect())
}

/* ---------------- 波形 ---------------- */

static LAST_WAVE: Mutex<Option<(PathBuf, Arc<Vec<u8>>)>> = Mutex::new(None);

/// 整条声音的峰值（每秒 `timeline::PEAK_RATE` 个）：内存里有就用，其次读缓存文件，都没有才解码一遍
async fn wave_hi(core: &Core, id: i64, src: &Path) -> Result<Arc<Vec<u8>>> {
    sweep_once(core);
    let cache = core.paths.thumbs.join("wave").join(format!("{id}-{}-r{}.bin", stamp(src), timeline::PEAK_RATE));
    let hit = |c: &Path| LAST_WAVE.lock().unwrap().as_ref().filter(|(p, _)| p == c).map(|(_, k)| k.clone());
    if let Some(k) = hit(&cache) {
        return Ok(k);
    }
    let _one = BUILD.lock().await;
    if let Some(k) = hit(&cache) {
        return Ok(k);
    }
    let hi = match std::fs::read(&cache).ok().filter(|b| !b.is_empty()) {
        Some(b) => b,
        None => {
            let t0 = std::time::Instant::now();
            let v = timeline::peaks_hi(&core.toolbox(), src).await?;
            tracing::info!("算波形：素材 {id}，{} 个峰值，用了 {} 毫秒", v.len(), t0.elapsed().as_millis());
            if let Some(d) = cache.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            // 先写到旁边再改名：写到一半被结束时不会留下半份被当成整条的
            let tmp = cache.with_extension("part");
            if std::fs::write(&tmp, &v).is_ok() {
                let _ = std::fs::rename(&tmp, &cache);
            }
            v
        }
    };
    let hi = Arc::new(hi);
    *LAST_WAVE.lock().unwrap() = Some((cache, hi.clone()));
    Ok(hi)
}

/// `library_waveform`：不带范围时照旧（`ops::library::waveform`：整条的 n 个峰值，剪辑面板和素材卡片在用）；带了 `from` / `to` 是时间轴要的那一段
pub async fn waveform(core: &Core, id: i64, n: Option<usize>, from: Option<f64>, to: Option<f64>) -> Result<Vec<f32>> {
    if from.is_none() && to.is_none() {
        return super::library::waveform(core, id, n).await;
    }
    waveform_at(core, id, n, from, to).await
}

/// `library_waveform` 带了 `from` / `to` 时：`[from, to]` 这一段的 `n` 个 0..1 的峰值（默认 150，8 到 1000）。
/// 整条声音只解码一次，放大、挪动都从存下来的峰值里取；高低按整条的最大值算，放大以后和全长时是同一个比例
pub async fn waveform_at(core: &Core, id: i64, n: Option<usize>, from: Option<f64>, to: Option<f64>) -> Result<Vec<f32>> {
    let (a, p) = asset_path(core, id)?;
    let n = n.unwrap_or(150).clamp(8, 1000);
    // 对象存储：先把文件取回临时盘（本地卷什么都不做）
    let _held = core.hold(&p).await?;
    let hi = wave_hi(core, id, &p).await?;
    let dur = a.duration.filter(|d| *d > 0.0).unwrap_or(hi.len() as f64 / timeline::PEAK_RATE as f64);
    // 不是数的（手机接口的查询串里能写 from=NaN）当成没给：NaN 进了 clamp 的下界会 panic
    let from = from.filter(|x| x.is_finite()).unwrap_or(0.0).clamp(0.0, dur);
    let to = to.filter(|x| x.is_finite()).unwrap_or(dur).clamp(from, dur);
    Ok(timeline::peaks_window(&hi, from, to, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyframes_whole_or_window() {
        let all: Vec<f64> = (0..50).map(|k| k as f64 * 2.0).collect();
        // 不带范围、不多：整条给
        let k = keys_window(&all, None, None, 100.0, 1000);
        assert_eq!((k.keys.len(), k.total, k.from, k.to), (50, 50, 0.0, 100.0));
        // 不带范围、太多：只给前面的，to 是给到的最后一个
        let k = keys_window(&all, None, None, 100.0, 10);
        assert_eq!((k.keys.len(), k.total, k.to), (10, 50, 18.0));
        // 带范围：这一截里的，两头各多带一个
        let k = keys_window(&all, Some(11.0), Some(15.0), 100.0, 1000);
        assert_eq!(k.keys, [10.0, 12.0, 14.0, 16.0]);
        assert_eq!((k.total, k.from), (50, 11.0));
        // 范围正好落在关键帧上
        let k = keys_window(&all, Some(12.0), Some(14.0), 100.0, 1000);
        assert_eq!(k.keys, [10.0, 12.0, 14.0, 16.0]);
        // 范围在开头、结尾
        assert_eq!(keys_window(&all, Some(0.0), Some(1.0), 100.0, 1000).keys, [0.0, 2.0]);
        assert_eq!(keys_window(&all, Some(97.0), None, 100.0, 1000).keys, [96.0, 98.0]);
        // 带范围也不超过一次的上限
        assert_eq!(keys_window(&all, Some(0.0), Some(100.0), 100.0, 5).keys.len(), 5);
        assert!(keys_window(&[], Some(0.0), Some(9.0), 10.0, 5).keys.is_empty());
    }

    #[test]
    fn lanes_supersede() {
        let a = lane_start(7, "x");
        assert!(lane_live(7, "x", a));
        let b = lane_start(7, "x");
        assert!(!lane_live(7, "x", a) && lane_live(7, "x", b), "同一个 lane 新的顶掉旧的");
        let c = lane_start(7, "y");
        assert!(lane_live(7, "x", b) && lane_live(7, "y", c), "别的 lane 不受影响");
        lane_stop(7, "x");
        assert!(!lane_live(7, "x", b) && lane_live(7, "y", c));
        lane_stop(7, "y");
    }

    // ------------------------------------------------------------------ 用真的 ffmpeg 做的（本机没有就跳过）

    use crate::edl::Segment;
    use crate::library::NewAsset;
    use std::time::Duration;

    /// PATH 上那个 ffmpeg 的大版本号（「ffmpeg version 8.0.1 …」的 8；读不出、自己编的没有版本号的算新的）
    fn ffmpeg_major() -> u32 {
        let out = std::process::Command::new("ffmpeg").arg("-version").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        let v = out.split_whitespace().nth(2).unwrap_or("").trim_start_matches('n');
        v.split('.').next().and_then(|x| x.parse().ok()).unwrap_or(u32::MAX)
    }

    fn have_ffmpeg() -> bool {
        let ok = |bin: &str| std::process::Command::new(bin).arg("-version").output().is_ok_and(|o| o.status.success());
        let both = ok("ffmpeg") && ok("ffprobe");
        if !both {
            eprintln!("没有 ffmpeg / ffprobe，跳过");
        }
        both
    }

    async fn open(dir: &Path) -> Core {
        let paths = crate::Paths::portable(dir);
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
        Core::open(crate::Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
    }

    /// 20 秒的测试片：320×180、25 帧、两秒一个关键帧，带一条正弦声音
    fn make_clip(to: &Path) {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        let st = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=20", "-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "50", "-keyint_min", "50", "-sc_threshold", "0", "-c:a", "aac", "-shortest"])
            .arg(to)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg 没生成测试片");
    }

    async fn dur(core: &Core, p: &Path) -> f64 {
        crate::ffmpeg::probe(&core.toolbox(), p).await.unwrap().duration.unwrap_or(0.0)
    }

    fn plan() -> Edl {
        Edl { segments: vec![Segment { id: 1, start: 1.3, end: 3.0 }, Segment { id: 2, start: 5.5, end: 8.2 }, Segment { id: 3, start: 12.1, end: 14.0 }], ..Default::default() }
    }

    /// 导出的四种组合：无损 / 精确 × 拼成一条 / 各自导出，用 ffprobe 核对时长和段数；结果进素材库、挂在原素材下面、标成片段
    #[tokio::test]
    async fn export_four_ways() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path()).await;
        let src = core.paths.movies.join("片子.mp4");
        make_clip(&src);
        let id = core.import_file(&src, None, None).await.unwrap();
        edl_set(&core, id, plan()).unwrap();
        let keys = keyframes(&core, id, None, None).await.unwrap().keys;
        assert_eq!(keys, (0..10).map(|k| k as f64 * 2.0).collect::<Vec<_>>(), "两秒一个关键帧");
        let files = |v: &Value| -> Vec<PathBuf> { serde_json::from_value(v["paths"].clone()).unwrap() };
        let near = |got: f64, want: f64, what: &str| assert!((got - want).abs() < 0.25, "{what}：{got} 秒，应该是 {want} 秒左右");
        // 无损是照搬原来的包：每段的结尾多带两三帧（B 帧的顺序）、声音按帧的边界切，一段会长出一点：
        // ffmpeg 8 上 0.1–0.2 秒，Ubuntu 22.04 带的 ffmpeg 4.4 上到 0.26 秒。不会短
        let near_copy = |got: f64, want: f64, segs: f64, what: &str| assert!(got > want - 0.1 && got < want + 0.4 * segs, "{what}：{got} 秒，应该是 {want} 秒多一点");

        // 无损、拼成一条：每段从前面最近的关键帧开始（0、4、12 秒），3 + 4.2 + 2 = 9.2 秒
        let r = export_edl(&core, id, ExportOpts { lossless: true, join: true, only: None }).await.unwrap();
        let ranges: Vec<(f64, f64)> = serde_json::from_value(r["ranges"].clone()).unwrap();
        assert_eq!(ranges, [(0.0, 3.0), (4.0, 8.2), (12.0, 14.0)]);
        assert!(ranges.iter().all(|(a, _)| keys.contains(a)), "每段的起点落在关键帧上");
        assert_eq!((r["files"].as_u64(), files(&r).len()), (Some(1), 1));
        near_copy(dur(&core, &files(&r)[0]).await, 9.2, 3.0, "无损拼成一条");
        near(r["secs"].as_f64().unwrap(), 9.2, "报的时长");
        assert_eq!(files(&r)[0].parent(), src.parent(), "放在原文件旁边");
        let a = core.lib.get(r["assetId"].as_i64().unwrap()).unwrap().unwrap();
        assert_eq!((a.parent_id, a.clip, a.kind.as_str()), (Some(id), true, "video"), "挂在原素材下面，标成片段");

        // 无损、各自导出：3 个文件，3、4.2、2 秒
        let r = export_edl(&core, id, ExportOpts { lossless: true, join: false, only: None }).await.unwrap();
        let f = files(&r);
        assert_eq!((r["files"].as_u64(), f.len(), r["assetIds"].as_array().map(Vec::len)), (Some(3), 3, Some(3)));
        for (p, want) in f.iter().zip([3.0, 4.2, 2.0]) {
            near_copy(dur(&core, p).await, want, 1.0, "无损各自导出");
        }

        // 精确、拼成一条：从标的那一帧开始，1.7 + 2.7 + 1.9 = 6.3 秒
        let r = export_edl(&core, id, ExportOpts { lossless: false, join: true, only: None }).await.unwrap();
        assert_eq!(serde_json::from_value::<Vec<(f64, f64)>>(r["ranges"].clone()).unwrap(), [(1.3, 3.0), (5.5, 8.2), (12.1, 14.0)]);
        assert_eq!(files(&r).len(), 1);
        near(dur(&core, &files(&r)[0]).await, 6.3, "精确拼成一条");

        // 精确、各自导出
        let r = export_edl(&core, id, ExportOpts { lossless: false, join: false, only: None }).await.unwrap();
        let f = files(&r);
        assert_eq!(f.len(), 3);
        for (p, want) in f.iter().zip([1.7, 2.7, 1.9]) {
            near(dur(&core, p).await, want, "精确各自导出");
        }

        // 只导出一段（段列表里的「单独导出」）；只留一段时就是现在的「剪辑」，文件名也一样
        let r = export_edl(&core, id, ExportOpts { lossless: false, join: true, only: Some(2) }).await.unwrap();
        assert_eq!(files(&r).len(), 1);
        near(dur(&core, &files(&r)[0]).await, 2.7, "单独导出第 2 段");
        assert!(files(&r)[0].file_name().unwrap().to_string_lossy().starts_with("片子 0.05,5-0.08,2"), "{:?}", files(&r)[0]);
        assert!(export_edl(&core, id, ExportOpts { only: Some(99), ..Default::default() }).await.is_err(), "没有这一段");

        // 拼接用的中间文件夹都删了；原文件没动
        assert!(std::fs::read_dir(&core.paths.work).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with("edl-")));
        near(dur(&core, &src).await, 20.0, "原文件");
        // 进度：任务记着做到第几段
        let last = (1..=20).filter_map(|k| core.task(k)).filter(|t| t.kind == "export").last().unwrap();
        assert_eq!((last.st, last.asset_id), ("ok", Some(id)));

        // 没标过段：导不出
        edl_set(&core, id, Edl::default()).unwrap();
        assert!(export_edl(&core, id, ExportOpts::default()).await.is_err());
    }

    /// 无损导出的每一段从标的那个关键帧起，不退到再前面一个，也不跳到后一个。
    /// 关键帧不在整毫秒上（30 帧：3.333333 秒）、各种封装各试一遍：ffmpeg 按 `-ss` 找关键帧的规矩每种都不一样（edl_export.rs 的 `cut`）。
    /// 原来 30 帧的 MP4 上一半的关键帧会退到前一个（这里是开头多出 3.3 秒），MKV 每次都退。
    /// 七种都试只在量过的版本上（ffmpeg 8、随包的 9）。更老的只试 MP4、MKV：Ubuntu 22.04 的 apt 版是 4.4（CI 的 Linux 那一组用它），
    /// 这四个照样落得上；TS 不行，4.4 对 TS 的 `-ss`、`-to` 不扣文件开头那 1.4 秒，起止都不对（4.0–6.0 那一段成品 4.63 秒，该是 2.64 秒），
    /// 换偏移救不回来，报的起点也跟着不准。随包的不是这个版本，用户在设置里指定了这么老的 ffmpeg 才碰得上；FLV、转封装的 MOV 在 4.4 上没量过
    #[tokio::test]
    async fn lossless_export_starts_on_the_marked_keyframe() {
        if !have_ffmpeg() {
            return;
        }
        let measured = ffmpeg_major() >= 8;
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path()).await;
        let ff = |args: &[&str], to: &Path| {
            let st = std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(to).status().unwrap();
            assert!(st.success(), "ffmpeg 没生成 {}", to.display());
        };
        // 12 秒、30 帧、100 帧一个关键帧（0、3.333、6.667、10 秒）
        let gen = |bf: &str, to: &Path| {
            ff(&["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=12", "-f", "lavfi", "-i", "sine=frequency=440:duration=12", "-c:v", "libx264", "-bf", bf, "-g", "100", "-keyint_min", "100", "-sc_threshold", "0", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"], to)
        };
        let m = &core.paths.movies;
        std::fs::create_dir_all(m).unwrap();
        gen("0", &m.join("nob.mp4"));
        gen("2", &m.join("b.mp4"));
        gen("2", &m.join("b.mkv"));
        gen("0", &m.join("nob.mkv"));
        let remux = |from: &str, to: &str| ff(&["-i", &m.join(from).display().to_string(), "-c", "copy"], &m.join(to));
        remux("b.mkv", "b.ts");
        remux("b.mkv", "b.flv");
        remux("b.mkv", "b2.mov");
        let all = ["nob.mp4", "b.mp4", "b.mkv", "nob.mkv", "b.ts", "b.flv", "b2.mov"];
        for name in if measured { &all[..] } else { &all[..4] } {
            let src = m.join(name);
            let id = core.import_file(&src, None, None).await.unwrap();
            let keys = keyframes(&core, id, None, None).await.unwrap().keys;
            // 时间轴上的时间是从文件开头算的（MKV 的声音比画面早开始 0.023 秒，关键帧就是 0.023、3.356……）。
            // 间隔拿第 2、3 个比，不拿第 1 个：ffmpeg 4.4 的 ffprobe 把 MKV 的第一包报成 0、后面的照样带着 0.023（Ubuntu 22.04 的 apt 版，CI 的 Linux 那一组用它）；
            // 下面两段用的也是第 2、3 个
            assert!(keys.len() == 4 && keys[0] < 0.2 && (keys[1] - 3.3333).abs() < 0.05 && (keys[2] - keys[1] - 3.3333).abs() < 0.002, "{name} 的关键帧：{keys:?}");
            // 两段：4.0–6.0（前面最近的关键帧是 3.333 那个）、7.0–9.5（6.667 那个）
            edl_set(&core, id, Edl { segments: vec![Segment { id: 1, start: 4.0, end: 6.0 }, Segment { id: 2, start: 7.0, end: 9.5 }], ..Default::default() }).unwrap();
            let r = export_edl(&core, id, ExportOpts { lossless: true, join: false, only: None }).await.unwrap();
            let ranges: Vec<(f64, f64)> = serde_json::from_value(r["ranges"].clone()).unwrap();
            assert!((ranges[0].0 - keys[1]).abs() < 0.001 && (ranges[1].0 - keys[2]).abs() < 0.001, "{name}：报的起点 {ranges:?}");
            let files: Vec<PathBuf> = serde_json::from_value(r["paths"].clone()).unwrap();
            for (p, want) in files.iter().zip([6.0 - keys[1], 9.5 - keys[2]]) {
                let got = dur(&core, p).await;
                // 照搬包：结尾会多带两三帧（见 export_four_ways）；退到前一个关键帧会多 3.3 秒，跳到后一个会少 3.3 秒
                assert!(got > want - 0.15 && got < want + 0.5, "{name}：成品 {got} 秒，从标的关键帧起应该是 {want} 秒多一点");
            }
            // 同一个文件夹里不留试剪的那几份
            let (stem, ext) = (src.file_stem().unwrap().to_string_lossy().to_string(), src.extension().unwrap().to_string_lossy().to_string());
            let left: Vec<String> = std::fs::read_dir(m).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with(&format!("{stem} ")) && n.ends_with(&format!(".{ext}"))).collect();
            assert_eq!(left.len(), 2, "{name}：{left:?}");
        }
    }

    /// 只有声音的文件：无损、精确都是直接复制，能拼成一条
    #[tokio::test]
    async fn export_audio() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path()).await;
        let src = core.paths.music.join("声音.m4a");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        assert!(std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:duration=12", "-c:a", "aac"]).arg(&src).status().unwrap().success());
        let id = core.import_file(&src, None, None).await.unwrap();
        edl_set(&core, id, Edl { segments: vec![Segment { id: 1, start: 1.0, end: 3.0 }, Segment { id: 2, start: 6.0, end: 9.0 }], ..Default::default() }).unwrap();
        assert!(keyframes(&core, id, None, None).await.unwrap().keys.is_empty(), "声音没有关键帧");
        let r = export_edl(&core, id, ExportOpts { lossless: false, join: true, only: None }).await.unwrap();
        let f: Vec<PathBuf> = serde_json::from_value(r["paths"].clone()).unwrap();
        let d = dur(&core, &f[0]).await;
        assert!((d - 5.0).abs() < 0.35, "两段声音拼起来 {d} 秒");
        assert_eq!(core.lib.get(r["assetId"].as_i64().unwrap()).unwrap().unwrap().kind, "audio");
    }

    /// 假的 ffmpeg：往输出（最后一个参数）写一点；第 1 次调用正常结束，从第 2 次起 `then`（wait 一直等 / fail 出错退出）。
    /// `name` 里要有 ffmpeg：设置里指定了 ffmpeg 时 ffprobe 在它旁边找（名字里的 ffmpeg 换成 ffprobe），那一个转给真的 ffprobe
    fn fake_ffmpeg(dir: &Path, name: &str, then: &str) -> PathBuf {
        crate::tools::testkit::fake(dir, &name.replace("ffmpeg", "ffprobe"), "exec ffprobe \"$@\"", "& ffprobe @args\nexit $LASTEXITCODE");
        let cnt = dir.join(format!("{name}.count"));
        let (sh, ps) = if then == "wait" { ("exec sleep 30", "Start-Sleep -Seconds 30") } else { ("exit 1", "exit 1") };
        crate::tools::testkit::fake(
            dir,
            name,
            &format!("for a; do out=\"$a\"; done\nn=$(cat '{c}' 2>/dev/null || echo 0)\necho $((n+1)) > '{c}'\nprintf 'half' > \"$out\"\nif [ \"$n\" -ge 1 ]; then {sh}; fi\nexit 0", c = cnt.display()),
            &format!("$n = 0\nif (Test-Path '{c}') {{ $n = [int](Get-Content '{c}') }}\nSet-Content '{c}' ($n + 1)\n[IO.File]::WriteAllText($args[-1], 'half')\nif ($n -ge 1) {{ {ps} }}\nexit 0", c = cnt.display()),
        )
    }

    fn calls(dir: &Path, name: &str) -> u32 {
        std::fs::read_to_string(dir.join(format!("{name}.count"))).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
    }

    /// 导出到一半取消、导出到一半出错：这一次写出来的文件一个不留（已经剪好的那一段也删），中间文件夹删掉，素材库里不多东西
    #[tokio::test]
    async fn cancelled_or_failed_export_leaves_nothing() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path()).await;
        let src = core.paths.movies.join("片子.mp4");
        make_clip(&src);
        let id = core.import_file(&src, None, None).await.unwrap();
        edl_set(&core, id, plan()).unwrap();
        let before = core.lib.count().unwrap();
        let left = |core: &Core| -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&core.paths.movies).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
            v.extend(std::fs::read_dir(&core.paths.work).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("edl-")));
            v.sort();
            v
        };
        assert_eq!(left(&core), ["片子.mp4"]);
        for (k, join) in [false, true].into_iter().enumerate() {
            // 取消：第 1 段剪好了，第 2 段写到一半
            let name = format!("ffmpeg-wait-{k}");
            core.patch_settings(&json!({"hwEncode": false, "ffmpegPath": fake_ffmpeg(dir.path(), &name, "wait")})).unwrap();
            let c2 = core.clone();
            let run = tokio::spawn(async move { export_edl(&c2, id, ExportOpts { lossless: true, join, only: None }).await });
            let t0 = std::time::Instant::now();
            while calls(dir.path(), &name) < 2 {
                assert!(t0.elapsed() < Duration::from_secs(20), "假的 ffmpeg 没有跑到第 2 段");
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
            assert!(left(&core).len() > 1, "这时候应该有写了一半的东西：{:?}", left(&core));
            let task = (1..=50).filter_map(|i| core.task(i)).find(|t| t.kind == "export" && t.st == "run").expect("导出任务在跑");
            assert_eq!(task.step, Some((2, 3)), "任务记着做到第 2 段、共 3 段");
            assert!(core.cancel_task(task.id));
            let r = tokio::time::timeout(Duration::from_secs(5), run).await.expect("取消以后马上回来").unwrap();
            assert_eq!(r.unwrap_err().to_string(), crate::tasks::CANCELLED);
            assert_eq!(left(&core), ["片子.mp4"], "取消以后不留文件（拼成一条 = {join}）");
            assert_eq!(core.task(task.id).unwrap().st, "cancel");

            // 出错：第 2 段 ffmpeg 报错退出
            let name = format!("ffmpeg-fail-{k}");
            core.patch_settings(&json!({"ffmpegPath": fake_ffmpeg(dir.path(), &name, "fail")})).unwrap();
            assert!(export_edl(&core, id, ExportOpts { lossless: true, join, only: None }).await.is_err());
            assert_eq!(left(&core), ["片子.mp4"], "出错以后不留文件（拼成一条 = {join}）");
        }
        assert_eq!(core.lib.count().unwrap(), before, "素材库里没有多东西");
    }

    /// 关键帧、小图、波形：第一次生成，之后用缓存（把缓存里的内容换掉，再要一次拿到的是换过的）
    #[tokio::test]
    async fn timeline_data_is_cached() {
        if !have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let core = open(dir.path()).await;
        let src = core.paths.movies.join("片子.mp4");
        make_clip(&src);
        let id = core.import_file(&src, None, None).await.unwrap();
        let thumbs = core.paths.thumbs.clone();
        let st = stamp(&src);

        // 关键帧：整条读一次，写进 keys/；按范围要的是其中一截
        let k = keyframes(&core, id, None, None).await.unwrap();
        assert_eq!((k.keys.len(), k.total, k.keys[1]), (10, 10, 2.0));
        let cache = thumbs.join("keys").join(format!("{id}-{st}.json"));
        assert!(cache.exists());
        assert_eq!(keyframes(&core, id, Some(5.0), Some(7.0)).await.unwrap().keys, [4.0, 6.0, 8.0]);
        // 另一条「素材」的文件根本不是视频：有缓存就用缓存，不去读文件
        let fake = core.paths.movies.join("不是视频.mp4");
        std::fs::write(&fake, b"x").unwrap();
        let fid = core.lib.add(&NewAsset { kind: "video".into(), title: "假的".into(), path: fake.clone(), duration: Some(9.0), ..Default::default() }).unwrap();
        assert!(keyframes(&core, fid, None, None).await.is_err(), "没有缓存时读不出来");
        std::fs::write(thumbs.join("keys").join(format!("{fid}-{}.json", stamp(&fake))), b"[0.0,3.5]").unwrap();
        assert_eq!(keyframes(&core, fid, None, None).await.unwrap().keys, [0.0, 3.5]);

        // 小图：全长 10 张是 2 秒一级，10 张各不相同；再要一次不重新取（文件没被重写）
        let f = frames_at(&core, id, None, None, Some(10), None).await.unwrap();
        assert_eq!(f.len(), 10);
        let level = thumbs.join("strip").join(format!("{id}-{st}-t2000"));
        assert!(f.iter().all(|p| p.parent() == Some(level.as_path()) && p.exists()));
        assert_eq!(f.iter().collect::<BTreeSet<_>>().len(), 10);
        std::fs::write(&f[3], b"marker").unwrap();
        let again = frames_at(&core, id, None, None, Some(10), None).await.unwrap();
        assert_eq!(again, f);
        assert_eq!(std::fs::read(&f[3]).unwrap(), b"marker", "取过的直接用");
        // 往右挪一半：重叠的那几张是同一批文件
        let half = frames_at(&core, id, Some(10.0), Some(20.0), Some(5), None).await.unwrap();
        assert_eq!(half, f[5..]);
        // 放大：换一级，另一个文件夹
        let zoom = frames_at(&core, id, Some(4.0), Some(8.0), Some(4), None).await.unwrap();
        assert!(zoom.iter().all(|p| p.parent() == Some(thumbs.join("strip").join(format!("{id}-{st}-t1000")).as_path()) && p.exists()));
        // 取到一半留下的临时文件不算数
        assert!(std::fs::read_dir(&level).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("part")));
        // 这个 lane 不要了；声音、不存在的素材要不了小图
        assert!(frames_at(&core, id, None, None, Some(0), Some("tl".into())).await.unwrap().is_empty());
        assert!(frames_at(&core, 999, None, None, None, None).await.is_err());

        // 波形：整条算一次存成每秒 50 个；正弦声音到处一样响
        let w = waveform_at(&core, id, Some(40), None, None).await.unwrap();
        assert_eq!(w.len(), 40);
        assert!(w.iter().all(|x| *x > 0.3), "{w:?}");
        let wc = thumbs.join("wave").join(format!("{id}-{st}-r50.bin"));
        let n = std::fs::read(&wc).unwrap().len();
        assert!((990..=1010).contains(&n), "20 秒的声音应该是一千个峰值左右，实际 {n}");
        assert_eq!(waveform_at(&core, id, Some(12), Some(3.0), Some(6.0)).await.unwrap().len(), 12);
    }

    #[test]
    fn sweep_removes_only_old_cache() {
        let dir = tempfile::tempdir().unwrap();
        let t = dir.path();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
        let age = |p: &Path| std::fs::File::open(p).unwrap().set_modified(old).unwrap();
        std::fs::create_dir_all(t.join("strip/1-1-t1000")).unwrap();
        std::fs::write(t.join("strip/1-1-t1000/0.jpg"), b"x").unwrap();
        std::fs::create_dir_all(t.join("strip/2-2-t1000")).unwrap();
        age(&t.join("strip/2-2-t1000"));
        std::fs::create_dir_all(t.join("wave")).unwrap();
        std::fs::write(t.join("wave/1-1-r50.bin"), b"x").unwrap();
        std::fs::write(t.join("wave/2-2-r50.bin"), b"x").unwrap();
        age(&t.join("wave/2-2-r50.bin"));
        // 封面不在这三个目录里，再旧也不动
        std::fs::write(t.join("123.jpg"), b"x").unwrap();
        age(&t.join("123.jpg"));
        sweep(t, std::time::Duration::from_secs(30 * 86_400));
        assert!(t.join("strip/1-1-t1000/0.jpg").exists() && t.join("wave/1-1-r50.bin").exists() && t.join("123.jpg").exists());
        assert!(!t.join("strip/2-2-t1000").exists() && !t.join("wave/2-2-r50.bin").exists());
    }
}
