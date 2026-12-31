//! 素材库：查询、标签、移除、逐句字幕、搜台词、查重、胶片条、波形、网站字幕列表、放进素材库。

use super::{asset, asset_path};
use crate::config::Paths;
use crate::library::{Asset, CueSearch, Library, Query};
use crate::queue::ImportReport;
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 素材库一页：`items` 是这一页，`total` 是符合筛选的总数，`all` 是库里一共多少，`sites` / `tags` 给筛选条用。
#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub items: Vec<Asset>,
    pub total: u64,
    pub all: u64,
    pub sites: Vec<(String, u64)>,
    pub tags: Vec<(String, u64)>,
}

/// `library_query`：素材库一页。翻页用 q.limit / q.offset。
pub fn query(core: &Core, q: &Query) -> Result<Page> {
    let lib = &core.lib;
    let (items, total) = lib.query(q)?;
    Ok(Page { items, total, all: lib.count()?, sites: lib.sites()?, tags: lib.tags()? })
}

/// `library_tags`：加一个标签（`add`）或去掉一个（`remove`，两个都给时只去掉），回这条素材现在的标签
pub fn tags(core: &Core, id: i64, add: Option<String>, remove: Option<String>) -> Result<Vec<String>> {
    let lib = &core.lib;
    let tags = if let Some(t) = remove { lib.remove_tag(id, &t) } else { lib.add_tags(id, &add.into_iter().collect::<Vec<_>>()) }?;
    core.emit_library();
    Ok(tags)
}

/// 缩略图在我们自己的缓存目录里才删，用户自己的文件不动
pub fn drop_thumb(core: &Core, a: &Asset) {
    if let Some(t) = &a.thumb {
        if t.starts_with(&core.paths.thumbs) {
            let _ = std::fs::remove_file(t);
        }
    }
}

/// `library_remove`：只从素材库里去掉记录，不碰文件（文件已经不在了时用）
pub fn remove(core: &Core, id: i64) -> Result<()> {
    let a = asset(core, id)?;
    core.lib.remove(id)?;
    drop_thumb(core, &a);
    core.emit_library();
    Ok(())
}

/// `library_remove_missing` 的结果：去掉了的、文件又回来了所以留着的、没去成的
#[derive(Debug, Clone, Default, Serialize)]
pub struct RemovedMissing {
    pub done: Vec<i64>,
    pub back: Vec<i64>,
    pub failed: Vec<Value>,
}

/// `library_remove_missing`：把文件已经不在了的一批从素材库里去掉，任何文件都不碰。
/// 每条去掉之前再看一眼：文件又回来了的（外置盘刚接上）留着不去——用户确认的是「清掉失效的」，不是删还在的素材。
/// 看不了在不在的（没有权限、网络盘报错）也留着，报在 failed 里。
/// 已经不在素材库里的算去掉了。最后只发一个 library 事件（几百条时界面只重读一次）
pub fn remove_missing(core: &Core, ids: &[i64]) -> RemovedMissing {
    let mut r = RemovedMissing::default();
    for &id in ids {
        match core.lib.get(id) {
            Ok(None) => r.done.push(id),
            Ok(Some(a)) if a.exists => r.back.push(id),
            Ok(Some(a)) => match crate::library::is_gone(&a.path).map_err(anyhow::Error::from).and_then(|gone| if gone { core.lib.remove(id).map(|_| true) } else { Ok(false) }) {
                Ok(true) => {
                    drop_thumb(core, &a);
                    r.done.push(id);
                }
                Ok(false) => r.back.push(id),
                Err(e) => r.failed.push(json!({"id": id, "err": e.to_string()})),
            },
            Err(e) => r.failed.push(json!({"id": id, "err": e.to_string()})),
        }
    }
    if !r.done.is_empty() {
        core.emit_library();
    }
    tracing::info!("清掉失效的素材：去掉 {} 条，文件又回来了留着 {} 条，没去成 {} 条", r.done.len(), r.back.len(), r.failed.len());
    r
}

/// `library_cues`：某条素材的逐句字幕（lang 不给时取原文那一份）：{lang, langs, cues}
pub fn cues(core: &Core, id: i64, lang: Option<&str>) -> Result<Value> {
    let (l, cues) = core.lib.cues(id, lang)?;
    let langs: Vec<String> = core.lib.cue_langs(id)?.into_iter().map(|x| x.0).collect();
    Ok(json!({"lang": l, "langs": langs, "cues": cues}))
}

/// `library_cues_search`：搜台词（素材库搜索时网格上面的「字幕里说到的」）：哪些素材的哪几句里有这几个字，每个素材前 per 句（默认 3，最多 20），最多 50 个素材。
/// kind：素材库顶上的类型筛选（视频 / 音频）；别的类型没有字幕，给了别的当成没给
pub fn cues_search(core: &Core, q: &str, per: Option<usize>, kind: Option<String>) -> Result<CueSearch> {
    let kind = kind.filter(|k| k == "video" || k == "audio");
    core.lib.search_cues_in(q, kind.as_deref(), per.unwrap_or(3).clamp(1, 20), 50)
}

/// 这个链接是不是已经下载过：回 {found, assetId, title, where, dur, kind}。
/// `urls` 是要下载的链接（M3U8 可以把各清晰度的地址一起带上）；`page_url` 是整页下载时的页面地址，来源页面是它的视频也算下过。
/// 录直播、只下一段、存的网页和整站不算（`Library::find_by_url` 的规则）；只查库、不联网。
/// 插件宿主的 `check`（`native_host::check`）和下载页输入框的「素材库里已有」（[`find_url`]）都是它
pub fn downloaded(lib: &Library, paths: &Paths, urls: &[String], page_url: Option<&str>) -> Result<Value> {
    let mut hit = None;
    for u in urls {
        if let Some(a) = lib.find_by_url(u, false)? {
            hit = Some(a);
            break;
        }
    }
    if hit.is_none() {
        if let Some(p) = page_url {
            hit = lib.find_by_url(p, true)?;
        }
    }
    Ok(match hit {
        Some(a) => json!({"found": true, "assetId": a.id, "title": a.title, "where": paths.human_dir(&a.path), "dur": a.dur, "kind": a.kind}),
        None => json!({"found": false}),
    })
}

/// `library_find_url`：下载页输入框：这个链接素材库里有没有（「素材库里已有 · 打开」）。有就回 `{id, title}`。
/// 和插件的「下载过了」同一套规则（[`downloaded`]），链接原样和规整过的（`detect::canonical`）都查
pub fn find_url(core: &Core, url: &str) -> Result<Option<Value>> {
    let canon = crate::detect::canonical(url);
    let mut urls = vec![url.to_string()];
    if canon != url {
        urls.push(canon);
    }
    let v = downloaded(&core.lib, &core.paths, &urls, None)?;
    Ok((v["found"] == true).then(|| json!({"id": v["assetId"], "title": v["title"]})))
}

/// `library_import`：把文件、文件夹放进素材库（`Core::import_paths`）：文件留在原来的位置。
/// 放的过程里每放一个调一次 `on_progress`（第几个、一共几个）；放完、发素材库事件之前调 `on_added`（放进去的和本来就在的素材），
/// 桌面端在这里放行 asset 协议的范围，页面收到事件去读的时候就能显示
pub async fn import(core: &Core, paths: &[PathBuf], on_progress: impl FnMut(usize, usize), on_added: impl FnOnce(&[Asset])) -> Result<ImportReport> {
    let r = core.import_paths(paths, on_progress).await?;
    let assets: Vec<Asset> = r.added.iter().chain(r.existed.iter()).filter_map(|id| core.lib.get(*id).ok().flatten()).collect();
    on_added(&assets);
    core.emit_library();
    Ok(r)
}

/// 放进素材库的进度给页面的事件：桌面端发成 `captae://import`，HTTP 接口的事件通道里是 `{"type": "import", "done", "total"}`
pub fn import_progress(done: usize, total: usize) -> Value {
    json!({"done": done, "total": total})
}

/// 文件修改时间（秒），用来让缓存跟着文件变
fn stamp(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// `library_frames`：剪辑面板的胶片条：均匀取几帧小图（默认 10，最多 30），缓存在缩略图目录的 `strip/<素材>-<文件修改时间>-<几帧>/` 里。
pub async fn frames(core: &Core, id: i64, n: Option<usize>) -> Result<Vec<PathBuf>> {
    let (a, p) = asset_path(core, id)?;
    let d = a.duration.filter(|d| *d > 0.0).ok_or_else(|| anyhow!(tr!("不知道这个视频有多长")))?;
    let n = n.unwrap_or(10).clamp(1, 30);
    // 对象存储：先把文件取回临时盘（本地卷什么都不做）
    let _held = core.hold(&p).await?;
    let dir = core.paths.thumbs.join("strip").join(format!("{id}-{}-{n}", stamp(&p)));
    crate::ffmpeg::strip_frames(&core.toolbox(), &p, d, &dir, n).await
}

/// `library_waveform`：声音波形：`n` 个 0..1 的峰值（默认 48，8 到 400），缓存成缩略图目录里的 `wave/<素材>-<文件修改时间>-<n>.json`。
pub async fn waveform(core: &Core, id: i64, n: Option<usize>) -> Result<Vec<f32>> {
    let (_, p) = asset_path(core, id)?;
    let n = n.unwrap_or(48).clamp(8, 400);
    // 对象存储：先把文件取回临时盘（本地卷什么都不做）
    let _held = core.hold(&p).await?;
    let cache = core.paths.thumbs.join("wave").join(format!("{id}-{}-{n}.json", stamp(&p)));
    if let Some(v) = std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Vec<f32>>(&b).ok()) {
        return Ok(v);
    }
    let v = crate::ffmpeg::peaks(&core.toolbox(), &p, n).await?;
    if let Some(d) = cache.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&cache, serde_json::to_vec(&v).unwrap_or_default());
    Ok(v)
}

/// 本地识别、烧录能不能用。检查结果缓存一分钟：用户装好组件后不用重开 Captae
static CAPS: Mutex<Option<(Instant, bool, bool)>> = Mutex::new(None);

async fn capabilities(core: &Core) -> (bool, bool) {
    if let Some((t, w, b)) = *CAPS.lock().unwrap() {
        if t.elapsed() < Duration::from_secs(60) {
            return (w, b);
        }
    }
    let tools = core.toolbox();
    let (w, b) = tokio::join!(crate::subtitle::whisper_available(&tools), crate::ffmpeg::has_filter(&tools, "subtitles"));
    *CAPS.lock().unwrap() = Some((Instant::now(), w, b));
    (w, b)
}

/// `subtitle_tracks`：字幕面板要知道的：网站上有哪些字幕（按素材缓存）、文件有没有声音、本地识别和烧录能不能用，
/// 还有「译文从哪来」能选的网站字幕（`second`：界面语言的人工字幕、网站自动生成的、YouTube 自动翻译，好的在前，见 subtitle::second_options）。
/// 回 `{tracks, err, hasAudio, whisper, canBurn, second}`。`refresh` 为真时不用缓存，重新去网站读
pub async fn subtitle_tracks(core: &Core, id: i64, refresh: bool) -> Result<Value> {
    let a = asset(core, id)?;
    let url = if a.page.is_empty() { a.url.clone() } else { a.page.clone() };
    // 2026-12-17 起缓存里另存 YouTube 能自动翻译成的语言（autoTrans），换个名字，旧的缓存不用
    const KEY: &str = "subtitle_tracks2";
    let cached = if refresh {
        None
    } else {
        core.lib.cache_get(id, KEY)?.and_then(|(v, at)| {
            let v: Value = serde_json::from_str(&v).ok()?;
            // 读成功的留一周；读失败的（网络问题等）一小时后再试
            let ttl: i64 = if v["err"].is_null() { 7 * 86_400_000 } else { 3_600_000 };
            (crate::util::now_ms() - at < ttl).then_some(v)
        })
    };
    let site = match cached {
        Some(v) => v,
        None => {
            let v = match crate::subtitle::tracks_full(core, &url).await {
                Ok((t, auto)) => json!({"tracks": t, "autoTrans": auto, "err": null}),
                Err(x) => json!({"tracks": [], "autoTrans": [], "err": x.to_string()}),
            };
            core.lib.cache_set(id, KEY, &v.to_string())?;
            v
        }
    };
    let has_audio = if a.exists { crate::ffmpeg::probe(&core.toolbox(), &a.path).await.map(|p| p.has_audio).unwrap_or(true) } else { false };
    let (whisper, burn) = capabilities(core).await;
    // 「译文从哪来」按现在的界面语言算（换了语言不用重新去网站读）
    let tracks: Vec<crate::subtitle::Track> = serde_json::from_value(site["tracks"].clone()).unwrap_or_default();
    let auto: Vec<String> = serde_json::from_value(site["autoTrans"].clone()).unwrap_or_default();
    let second = crate::subtitle::second_options(&tracks, &auto, crate::i18n::current().code(), crate::login::is_youtube(&url));
    Ok(json!({"tracks": site["tracks"], "err": site["err"], "hasAudio": has_audio, "whisper": whisper, "canBurn": burn, "second": second}))
}

/// `site_snapshot`：复刻的整站里第一页的定格版（原网站的代码回放不了时看它）：按清单里各页的顺序，第一个真有这个文件的；没存成是 None。
///
/// 和 `Core::site_snapshot`（web.rs）结果一样。那一个在 `desktop` 特性下面（连着本机回放服务 site.rs），
/// 这里只读清单（`captae-site.json`）里各页的 `snapshot`，不开 `desktop` 也能用
pub fn site_snapshot(core: &Core, id: i64) -> Result<Option<PathBuf>> {
    let a = core.lib.get(id)?.ok_or_else(|| anyhow!(tr!("素材库里没有这一条")))?;
    if a.kind != "site" {
        return Err(anyhow!("not a site"));
    }
    let dir = a.path;
    let file = dir.join(MANIFEST);
    let b = std::fs::read(&file).map_err(|_| anyhow!("read {}", file.display()))?;
    let m: Value = match serde_json::from_slice(&b) {
        Ok(m) => m,
        // 旧版插件写的清单里可能有孤立的代理项转义：换成 U+FFFD 再读（同 site::Manifest::load）
        Err(e) => {
            let s = std::str::from_utf8(&b).map_err(|_| anyhow!(e.to_string()))?;
            serde_json::from_str(&crate::util::fix_lone_surrogates(s)).map_err(|_| anyhow!(e.to_string()))?
        }
    };
    let pages = m["pages"].as_array().cloned().unwrap_or_default();
    Ok(pages.iter().filter_map(|p| p["snapshot"].as_str()).filter(|s| !s.is_empty()).filter_map(safe_rel).map(|r| dir.join(r)).find(|f| f.is_file()))
}

/// 复刻的整站的清单文件名（同 `site::MANIFEST`）
const MANIFEST: &str = "captae-site.json";

/// 清单里写的相对路径：只许一层层往下走的普通名字（同 web.rs 的 `safe_rel`）
fn safe_rel(path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    let ok = !path.is_empty() && path.len() <= 400 && p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    ok.then(|| p.to_path_buf())
}
