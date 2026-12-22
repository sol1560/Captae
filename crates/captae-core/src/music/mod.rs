//! 加入 Apple Music：把素材库里的一条（下载的视频、音频）加进 macOS「音乐」，配好歌名、歌手、专辑、封面、纯文本歌词，逐字时间存成 TTML。
//!
//! 一条任务的步骤（[`add`]）：准备（认歌、找歌词，[`prepare`]，弹窗打开时就做，结果存一天）→ 准备文件（只要音频 / 音乐视频，[`media`]）→
//! 对歌词时间（要对时才有，[`align`]）→ 写入歌曲信息（[`tags`]，TTML 放在素材旁边）→ 加进「音乐」（[`host`]，只有 Mac 桌面端能做）。
//!
//! - 认歌：[`identify`]（ShazamKit + iTunes 查询；认不出按标题搜）、[`title`]（拆视频标题）
//! - 歌词：[`lyrics`]（AMLL TTML 歌词库、LRCLIB；TTML / LRC / lyricsfile 的读写）
//! - 时间对应：[`offset`]（MV 前面多一段、中间剪过时，歌词怎么挪；剪掉前后多出来的部分）
//!
//! Apple Music 不显示本地文件的同步歌词（逐行、逐字都不显示，macOS 27 的手册照样这么写），所以「音乐」里只有纯文本歌词，逐字时间只存下来。
//! 做法和为什么这样做见 `docs/DESIGN.md` 6.4，验证见维护者本机 `work/apple-music/`。

pub mod align;
pub mod host;
pub mod identify;
pub mod lyrics;
pub mod media;
pub mod offset;
pub mod tags;
pub mod title;

use crate::tasks::{Partial, Reporter, Scratch};
use crate::{tr, Core};
use anyhow::{anyhow, bail, Context, Result};
use host::{MusicHost, NotAllowed, Perm};
use identify::Identified;
use lyrics::{Line, Lyrics, Query, Source, Timing};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 「准备」的结果存多久
const PREP_MS: i64 = 24 * 3600 * 1000;
/// 找歌词时有一家因为网络出错没查成：结果只存这么久，过一会儿再打开弹窗重新找（不让一次网慢把差一点的歌词留一整天）
const PREP_DEGRADED_MS: i64 = 10 * 60 * 1000;

/// 存下的「准备」还能不能用：一般存一天，找歌词出错过的存 10 分钟
fn still_fresh(degraded: bool, age_ms: i64) -> bool {
    age_ms < if degraded { PREP_DEGRADED_MS } else { PREP_MS }
}
/// 加进「音乐」的哪个播放列表
pub const PLAYLIST: &str = "Captae";

/// 对外请求（LRCLIB、MusicBrainz、AMLL、iTunes）带的 User-Agent：认得出是 Captae（LRCLIB、MusicBrainz 要求）
pub fn ua() -> String {
    format!("Captae/{} ({})", env!("CARGO_PKG_VERSION"), env!("CARGO_PKG_REPOSITORY"))
}

/// 比名字用：小写、全角换半角、只留字母和数字（标点、空格、括号都去掉）
pub fn norm(s: &str) -> String {
    s.chars()
        .map(|c| match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// 两个名字有多像（0..1）：一个包含另一个（「晴天 Sunny Day」和「晴天」）至少 0.9
pub fn sim(a: &str, b: &str) -> f64 {
    let (x, y) = (norm(a), norm(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    if x == y {
        return 1.0;
    }
    let base = strsim::normalized_levenshtein(&x, &y);
    let short = x.chars().count().min(y.chars().count());
    if short >= 2 && (x.contains(&y) || y.contains(&x)) {
        base.max(0.9)
    } else {
        base
    }
}

/// 歌是怎么认出来的
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// Shazam 认出来的，信息来自 Apple Music 曲库
    Shazam,
    /// 按视频标题找到的，要核对
    Title,
    /// 没认出来，用视频标题填的
    #[default]
    None,
}

/// 歌曲信息（写进 MP4 标签的那些），界面上能改
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MusicMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub year: String,
    pub genre: String,
    pub composer: String,
    /// [第几首, 共几首]（共几首不知道时是 0）
    pub track: Option<[u32; 2]>,
    pub disc: Option<[u32; 2]>,
    pub explicit: Option<bool>,
    pub apple_music_id: Option<String>,
    pub isrc: Option<String>,
}

/// 封面的一个候选
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cover {
    /// itunes（曲库的封面，地址）/ frame（视频画面，本机文件）/ file（用户选的文件）
    pub kind: String,
    pub src: String,
}

/// 视频自带的人工字幕（不是自动生成的）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubTrack {
    pub lang: String,
    pub name: String,
}

/// 「准备」的结果，存进素材库（`asset_cache` 的 `music_meta`，一天）。歌词是原曲的时间，用的时候再按时间对应挪（[`fit`]）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prepared {
    pub at: i64,
    pub id: Identified,
    pub audio_dur: Option<f64>,
    pub has_video: bool,
    pub lyrics: Option<Lyrics>,
    #[serde(default)]
    pub subs: Vec<SubTrack>,
    /// 找歌词时有一家（AMLL、LRCLIB）出错没查成（不是查了没有）
    #[serde(default)]
    pub degraded: bool,
}

/// 给界面看的歌词情况
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsInfo {
    pub timing: Timing,
    pub source: Option<Source>,
    pub author: Option<String>,
    /// 找到的歌词有时间，但对不上这段音频（剪辑版本不一样、或者没认出来没法核对），时间已经去掉，要时间就在本机对
    pub offset_bad: bool,
    /// 前几行
    pub lines: Vec<String>,
    /// 全文（纯文本）
    pub text: String,
    pub subs: Vec<SubTrack>,
}

/// 剪掉前后多出来的部分：留 `[start, end)`，前面去掉 `head` 秒、后面去掉 `tail` 秒
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrimInfo {
    pub start: f64,
    pub end: f64,
    pub head: f64,
    pub tail: f64,
}

/// 能在本机对时间的组件装没装（`whisper` 语音识别、`align` 更准的对时间）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pack {
    pub key: String,
    pub ok: bool,
    /// M3：没装时是要下载多大，装了是占多大（字节）
    #[serde(default)]
    pub bytes: u64,
}

/// 加进去过的记录（`asset_cache` 的 `music`）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicAdded {
    /// 改放进「自动添加到音乐」文件夹的没有
    pub persistent_id: Option<String>,
    pub at: i64,
    pub form: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub timing: Timing,
    pub ttml: Option<PathBuf>,
    #[serde(default)]
    pub via_folder: bool,
}

/// 弹窗第一步拿到的东西（命令 `music_prepare`）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicPrep {
    pub asset_id: i64,
    pub identified_by: By,
    pub meta: MusicMeta,
    pub covers: Vec<Cover>,
    pub lyrics: LyricsInfo,
    pub has_video: bool,
    pub perm: Perm,
    pub packs: Vec<Pack>,
    pub added: Option<MusicAdded>,
    /// 只要音频时默认剪掉的前后（Shazam 认出来、时间对应画得清楚时才有）
    pub trim: Option<TrimInfo>,
}

/// 歌词怎么用
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LyricsChoice {
    /// auto（有时间就用，只有文字时能对就对）/ timed（用找到的时间）/ align（在本机对时间）/ text（只放文字）/ none（不要歌词）/ subs（用视频自带的字幕）
    #[serde(rename = "use")]
    pub use_: String,
    /// 用户改过、粘贴的文字（有它就不用找到的）
    pub text: Option<String>,
    pub subs_lang: Option<String>,
}

fn yes() -> bool {
    true
}

/// 加入的选项（命令 `task_music_add`、AI 助手、插件）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicAddOpts {
    /// audio / video；空的用设置里的「加入时默认」
    #[serde(default)]
    pub form: String,
    /// 界面改过的歌曲信息；没有就用认出来的
    #[serde(default)]
    pub meta: Option<MusicMeta>,
    /// 用哪张封面（`Cover::src`）；没有就用第一张
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub lyrics: LyricsChoice,
    /// 只要音频时剪掉前后多出来的部分（默认剪）
    #[serde(default = "yes")]
    pub trim: bool,
}

impl Default for MusicAddOpts {
    fn default() -> Self {
        MusicAddOpts { form: String::new(), meta: None, cover: None, lyrics: LyricsChoice::default(), trim: true }
    }
}

/// 加好了（任务的结果）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MusicDone {
    pub persistent_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub identified_by: By,
    pub lyrics_source: Option<Source>,
    pub lyrics_timing: Timing,
    pub ttml: Option<PathBuf>,
    /// 没被允许控制「音乐」，改放进了「自动添加到音乐」文件夹
    pub via_folder: bool,
    /// 加进去的文件：「音乐」复制了一份时是它那份
    pub path: Option<PathBuf>,
    /// 剪掉了前后（留下的 [开始, 结束]）
    pub trimmed: Option<[f64; 2]>,
    /// 要跟用户说一声的（比如「还不能在本机对时间，只放了文字」）
    pub note: Option<String>,
}

// ---------------------------------------------------------------- 准备

/// 认歌、找歌词（弹窗第一步）。一天之内再来直接用存下的，`force` 为真时重做
pub async fn prepare(core: &Core, host: Option<&Arc<dyn MusicHost>>, asset_id: i64, force: bool) -> Result<Prepared> {
    if !force {
        if let Some((v, at)) = core.lib.cache_get(asset_id, "music_meta")? {
            if let Ok(p) = serde_json::from_str::<Prepared>(&v) {
                if still_fresh(p.degraded, crate::util::now_ms() - at) {
                    return Ok(p);
                }
            }
        }
    }
    let (a, src) = crate::ops::asset_path(core, asset_id)?;
    let tools = core.toolbox();
    let probe = crate::ffmpeg::probe(&tools, &src).await?;
    if !probe.has_audio {
        bail!(tr!("这个文件没有声音"));
    }
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("music-{}", crate::util::now_ms()));
    std::fs::create_dir_all(&work)?;
    let _work = Scratch::new(&work);
    let guess = title::guess(&a.title, &a.uploader);
    let id = identify::identify(core, host, &src, probe.duration, &guess, a.thumb.as_deref(), &work).await?;
    let q = Query {
        title: id.meta.title.clone(),
        artist: id.meta.artist.clone(),
        album: id.meta.album.clone(),
        duration: id.song_dur,
        apple_id: id.meta.apple_music_id.clone(),
        isrc: id.meta.isrc.clone(),
        alt_titles: id.alt_titles.iter().cloned().chain(std::iter::once(guess.title.clone())).collect(),
    };
    // 认歌、找歌词时有地方一时出了错（不是「查了没有」）：这次的结果不全，只存十分钟
    let mut degraded = id.shaky;
    let mut ly = match lyrics::amll::lookup(core, &q).await {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("AMLL 歌词库没查成：{e:#}");
            degraded = true;
            None
        }
    };
    if ly.is_none() {
        ly = match lyrics::lrclib::lookup(&core.http(), &q).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!("LRCLIB 没查成：{e:#}");
                degraded = true;
                None
            }
        };
    }
    let page = if a.page.is_empty() { a.url.clone() } else { a.page.clone() };
    let mut subs = vec![];
    if page.starts_with("http") {
        match tokio::time::timeout(std::time::Duration::from_secs(40), crate::subtitle::tracks(core, &page)).await {
            Ok(Ok(ts)) => subs = ts.into_iter().filter(|t| !t.auto).map(|t| SubTrack { lang: t.code, name: t.name }).collect(),
            Ok(Err(e)) => tracing::info!("读不到视频自带的字幕：{e:#}"),
            Err(_) => tracing::info!("读视频自带的字幕超时了"),
        }
    }
    let p = Prepared { at: crate::util::now_ms(), id, audio_dur: probe.duration, has_video: probe.kind == "video", lyrics: ly, subs, degraded };
    core.lib.cache_set(asset_id, "music_meta", &serde_json::to_string(&p)?)?;
    Ok(p)
}

/// 找到的歌词能不能直接用（[`fit_detail`]）
#[derive(Debug, Clone, PartialEq)]
pub enum FitState {
    /// 直接用：只有文字，或者时间已经挪到这段音频上了
    Ready,
    /// 中间剪过：这几行落在不确定的地方，时间已经去掉，要在本机只对这几行（别的行已经挪好）；对不了就整份只当文字
    Uncertain(Vec<usize>),
    /// 没有 Shazam 的时间对应（按标题找到的、没认出来、关了 Shazam、对应画不出来）：外面的时间还是原曲的，
    /// 要先用本机识别核对（PLAN 2.4，[`align::verify`]）；对不了就只当文字
    Unverified,
}

/// 找到的歌词挪到这段音频的时间上：Shazam 认出来、时间对应画得出来的按对应挪；落在不确定地方的行、没法核对的时间交给本机对（M3）
pub fn fit_detail(p: &Prepared) -> (Option<Lyrics>, FitState) {
    let Some(mut l) = p.lyrics.clone() else { return (None, FitState::Ready) };
    if !l.timing.timed() {
        return (Some(l), FitState::Ready);
    }
    let m = match (p.id.by, &p.id.mapping) {
        (By::Shazam, Some(m)) => m,
        _ => return (Some(l), FitState::Unverified),
    };
    if let Some(s) = m.whole() {
        l.shift(s);
        return (Some(l), FitState::Ready);
    }
    let mut bad = vec![];
    for (i, line) in l.lines.iter_mut().enumerate() {
        let Some(a) = line.start else { continue };
        match m.shift_for(a, line.end.unwrap_or(a)) {
            Some(s) => shift_line(line, s),
            None => {
                bad.push(i);
                line.start = None;
                line.end = None;
                line.syls.clear();
                line.bg.clear();
            }
        }
    }
    if bad.is_empty() {
        (Some(l), FitState::Ready)
    } else {
        (Some(l), FitState::Uncertain(bad))
    }
}

/// 给弹窗看的：回（挪好的歌词, 时间是不是对不上被去掉了）。不确定、没法核对的整份只当文字（加入时能对就在本机对，见 [`add`]）
pub fn fit(p: &Prepared) -> (Option<Lyrics>, bool) {
    match fit_detail(p) {
        (l, FitState::Ready) => (l, false),
        (l, _) => (
            l.map(|mut l| {
                l.drop_times();
                l
            }),
            true,
        ),
    }
}

fn shift_line(l: &mut Line, d: f64) {
    let f = |t: f64| (t + d).max(0.0);
    l.start = l.start.map(f);
    l.end = l.end.map(f);
    for s in l.syls.iter_mut().chain(l.bg.iter_mut()) {
        s.start = f(s.start);
        s.end = f(s.end);
    }
}

/// 只要音频时默认剪掉的前后：Shazam 认出来、开头那组从原曲 0 开始、结尾那组到原曲结束才剪；前后各留 0.5 秒，多出来不到 1 秒的不剪
pub fn trim_of(p: &Prepared) -> Option<TrimInfo> {
    if p.id.by != By::Shazam {
        return None;
    }
    let (s, e) = p.id.mapping.as_ref()?.song_in_audio(p.id.song_dur?)?;
    let dur = p.audio_dur?;
    let start = if s - 0.5 > 1.0 { s - 0.5 } else { 0.0 };
    let end = if dur - (e + 0.5) > 1.0 { e + 0.5 } else { dur };
    if (start <= 0.0 && end >= dur) || end - start < 10.0 {
        return None;
    }
    Some(TrimInfo { start, end, head: start, tail: dur - end })
}

/// 给界面看的样子（命令 `music_prepare`）
pub async fn view(core: &Core, host: Option<&Arc<dyn MusicHost>>, asset_id: i64, p: &Prepared) -> MusicPrep {
    let (ly, bad) = fit(p);
    let lyrics = match ly {
        Some(l) => LyricsInfo { timing: l.timing, source: Some(l.source), author: l.author.clone(), offset_bad: bad, lines: l.preview(6), text: l.plain(), subs: p.subs.clone() },
        None => LyricsInfo { subs: p.subs.clone(), ..Default::default() },
    };
    let perm = match host {
        Some(h) => h.permission().await,
        None => Perm::Ask,
    };
    let (w, a) = (align::whisper_status(core).await, align::pack_status(core));
    let packs = vec![Pack { key: "whisper".into(), ok: w.ok, bytes: w.bytes }, Pack { key: "align".into(), ok: a.ok, bytes: a.bytes }];
    MusicPrep {
        asset_id,
        identified_by: p.id.by,
        meta: p.id.meta.clone(),
        covers: p.id.covers.clone(),
        lyrics,
        has_video: p.has_video,
        perm,
        packs,
        added: added(core, host, asset_id).await,
        trim: trim_of(p),
    }
}

/// 加进去过没有：记录里有、而且「音乐」里还在（在「音乐」里删掉了就当没加过）
pub async fn added(core: &Core, host: Option<&Arc<dyn MusicHost>>, asset_id: i64) -> Option<MusicAdded> {
    let (v, _) = core.lib.cache_get(asset_id, "music").ok().flatten()?;
    let rec: MusicAdded = serde_json::from_str(&v).ok()?;
    if let (Some(h), Some(pid)) = (host, rec.persistent_id.clone()) {
        if let Ok(false) = h.exists(pid).await {
            return None;
        }
    }
    Some(rec)
}

// ---------------------------------------------------------------- 加入

/// 加进去的文件放哪：保存位置（没设就是「音乐 › Captae」）下的「Apple Music」
fn out_dir(core: &Core) -> PathBuf {
    let s = core.settings();
    let root = Some(PathBuf::from(&s.save_dir)).filter(|p| p.is_absolute()).unwrap_or_else(|| core.paths.music.clone());
    root.join("Apple Music")
}

/// 下载一张网上的封面，或者读本机的图，做成 1400 以内的正方形 JPEG
async fn cover_bytes(core: &Core, src: &str, work: &Path) -> Result<Vec<u8>> {
    let tools = core.toolbox();
    let input = if src.starts_with("http://") || src.starts_with("https://") {
        let r = core.http().get(src).header("User-Agent", ua()).timeout(std::time::Duration::from_secs(30)).send().await?;
        if !r.status().is_success() {
            bail!("封面取不到：{}", r.status());
        }
        let p = work.join("cover-src");
        std::fs::write(&p, r.bytes().await?)?;
        p
    } else {
        PathBuf::from(src)
    };
    let out = work.join("cover.jpg");
    media::cover(&tools, &input, &out).await?;
    Ok(std::fs::read(&out)?)
}

/// 视频自带的字幕当歌词（这个视频自己的时间，不用挪）
async fn subs_lyrics(core: &Core, page: &str, lang: &str, work: &Path) -> Result<Lyrics> {
    let text = crate::subtitle::fetch_one(&core.toolbox(), page, lang, &work.join("subs-music"), None).await?;
    let cues = crate::subtitle::parse(&text);
    let mut l = Lyrics { source: Source::Subs, ..Default::default() };
    for c in cues {
        let t = c.text.lines().map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            l.lines.push(Line { start: Some(c.start), end: Some(c.end), text: t, ..Default::default() });
        }
    }
    l.recompute_timing();
    Ok(l)
}

/// TTML 放在素材旁边（`视频.ttml`）；那里已有一份不是 Captae 写的就换个名字；写不进去就放在加入的文件旁边
fn ttml_path(asset: &Path, fallback: &Path) -> PathBuf {
    let p = asset.with_extension("ttml");
    let ours = |p: &Path| std::fs::read_to_string(p).map(|s| s.contains(lyrics::ttml::MARK)).unwrap_or(false);
    let p = if p.exists() && !ours(&p) {
        // 「名 (2).ttml」「名 (3).ttml」里有上次自己写的就接着用它（原来每加一次多出一个编号文件，旧的没人删）
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let again = (2..100).map(|n| p.with_file_name(format!("{stem} ({n}).ttml"))).take_while(|c| c.exists()).find(|c| ours(c));
        again.unwrap_or_else(|| crate::util::unique_path(p))
    } else {
        p
    };
    let dir_ok = p.parent().is_some_and(|d| {
        let probe = d.join(format!(".captae-write-{}", std::process::id()));
        let ok = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    });
    if dir_ok {
        p
    } else {
        fallback.with_extension("ttml")
    }
}

/// 正在准备的输出文件名。两条加入任务同时进行、歌名一样时（同一首歌的两个来源，一个视频版一个音频版）不取到同一个文件名：
/// 取名到 ffmpeg 真的把文件建出来之间有一小会儿，光看盘上有没有会两边都取到「歌手 - 歌名.m4a」、写同一个文件
static BUSY_OUT: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// 占着的一个输出文件名，丢掉时放开
struct OutName(PathBuf);

impl Drop for OutName {
    fn drop(&mut self) {
        BUSY_OUT.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// `p` 没人用（盘上没有、也没有别的加入任务占着）就是它，不然加 " (2)"、" (3)"
fn reserve_out(p: PathBuf) -> OutName {
    let mut g = BUSY_OUT.lock().unwrap_or_else(|e| e.into_inner());
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    let mut c = p.clone();
    let mut n = 2;
    while crate::util::taken(&c) || g.contains(&c) {
        c = p.with_file_name(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    g.insert(c.clone());
    OutName(c)
}

/// 加入时要在本机对什么（M3）
#[derive(Debug, Clone, PartialEq)]
enum Todo {
    No,
    /// 整份对（只有文字；或者逐行时间、要对到每个字）
    All,
    /// 只对这几行（中间剪过、落在不确定地方的），别的行照外面的时间
    Only(Vec<usize>),
    /// 先核对外面的时间（没有 Shazam 的时间对应）
    Verify,
}

/// 整条任务（`ops::music::add` 套在 `run_task` 里调）。`rep` 报步骤和进度
pub async fn add(core: &Core, host: &Arc<dyn MusicHost>, asset_id: i64, opts: MusicAddOpts, rep: &Reporter) -> Result<MusicDone> {
    let (a, src) = crate::ops::asset_path(core, asset_id)?;
    // 存着认歌的结果就用它，不管过没过期：那是弹窗里用户看过、确认过的一份。
    // 原来过期了（结果不全的只存十分钟）会在这里悄悄重认一遍，这时网不通的话加进去的就和弹窗里看到的不一样（歌词没了、剪前后失效），也不报错
    let seen = core.lib.cache_get(asset_id, "music_meta")?.and_then(|(v, _)| serde_json::from_str::<Prepared>(&v).ok());
    let p = match seen {
        Some(p) => p,
        None => prepare(core, Some(host), asset_id, false).await?,
    };
    let form = if opts.form.is_empty() { core.settings().music_form } else { opts.form.clone() };
    let video = form == "video";
    if video && !p.has_video {
        bail!(tr!("这个文件没有画面，只能加成音频"));
    }
    let meta = opts.meta.clone().unwrap_or_else(|| p.id.meta.clone());
    if meta.title.trim().is_empty() {
        bail!(tr!("歌名不能是空的"));
    }
    let trim = if !video && opts.trim { trim_of(&p) } else { None };
    let tools = core.toolbox();
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("music-{}", crate::util::now_ms()));
    std::fs::create_dir_all(&work)?;
    let _work = Scratch::new(&work);

    // 歌词先定下来：要不要在本机对时间决定有几步
    let (fitted, mut state) = fit_detail(&p);
    let mut note = None;
    let use_ = if opts.lyrics.use_.is_empty() { "auto" } else { opts.lyrics.use_.as_str() };
    let mut ly: Option<Lyrics> = match (use_, opts.lyrics.text.as_deref().filter(|t| !t.trim().is_empty())) {
        ("none", _) => None,
        (_, Some(t)) => {
            state = FitState::Ready;
            Some(Lyrics::from_text(t, Source::User))
        }
        ("subs", None) => {
            state = FitState::Ready;
            let page = if a.page.is_empty() { a.url.clone() } else { a.page.clone() };
            let lang = opts.lyrics.subs_lang.clone().or_else(|| p.subs.first().map(|s| s.lang.clone())).ok_or_else(|| anyhow!(tr!("这个视频没有自带的字幕")))?;
            Some(subs_lyrics(core, &page, &lang, &work).await?)
        }
        ("text", None) => {
            state = FitState::Ready;
            fitted.map(|mut l| {
                l.drop_times();
                l
            })
        }
        _ => fitted,
    };
    // 要在本机做什么（M3）：只有文字时 auto、align 整份对；逐行时间又选了「在本机对到每个字」也整份对（拿逐行时间当窗口）；
    // 中间剪过的只对不确定的那几行；没有 Shazam 的先核对外面的时间
    let todo = match &state {
        _ if ly.as_ref().is_none_or(|l| l.is_empty()) => Todo::No,
        FitState::Ready => {
            let t = ly.as_ref().map(|l| l.timing).unwrap_or_default();
            if ((use_ == "align" || use_ == "auto") && !t.timed()) || (use_ == "align" && t == Timing::Line) {
                Todo::All
            } else {
                Todo::No
            }
        }
        FitState::Uncertain(v) => Todo::Only(v.clone()),
        FitState::Unverified => Todo::Verify,
    };
    let can_align = todo != Todo::No && align::available(core).await;
    if todo != Todo::No && !can_align {
        // 对不了：不确定的、没法核对的整份只当文字（不出一半对一半错的歌词）
        if state != FitState::Ready {
            if let Some(l) = ly.as_mut() {
                l.drop_times();
            }
        }
        if use_ == "align" {
            note = Some(tr!("没装语音识别，没能在本机对歌词时间，只放了歌词文字"));
        }
    }
    let n = if can_align { 4 } else { 3 };

    // 1. 准备文件
    let dir = out_dir(core);
    std::fs::create_dir_all(&dir).with_context(|| tr!("建不了文件夹：{path}", path = dir.display()))?;
    let artist = if meta.artist.trim().is_empty() { String::new() } else { format!("{} - ", meta.artist.trim()) };
    let name = crate::util::safe_name(&format!("{artist}{}", meta.title.trim()));
    let out_name = reserve_out(dir.join(format!("{name}.{}", if video { "m4v" } else { "m4a" })));
    let out = out_name.0.clone();
    rep.step(1, n, tr!("准备音频"));
    let span = 1.0 / n as f64;
    if video {
        media::video(&tools, &src, &out, |x| rep.pct(x * span)).await?;
    } else {
        media::audio(&tools, &src, &out, trim.map(|t| (t.start, t.end)), |x| rep.pct(x * span)).await?;
    }
    // 写的时候 ffmpeg 那一层自己看着这个文件（没写完就停会删）；写完以后归这里看：后面几步出错、被取消、Captae 退出时删掉。
    // 要等它写完再挂：两处同时登记同一个路径的话，里面那个写完一撤，退出时就不知道还有这个文件了（留下一个没标签的 .m4a）
    let part = Partial::new(&out);
    // 剪掉了前面：歌词往前挪（还没核对的外面的时间是原曲的，不挪；剪前后要有 Shazam 的时间对应，那时也不会是没核对的）
    if let (Some(t), Some(l)) = (trim, ly.as_mut()) {
        if l.timing.timed() && state != FitState::Unverified {
            l.shift(-t.start);
        }
    }

    // 2. 对歌词时间
    let mut k = 1;
    if can_align {
        k += 1;
        rep.step(k, n, tr!("对歌词时间"));
        let base = span * (k - 1) as f64;
        let l0 = ly.as_ref().unwrap();
        let on = |x: f64| rep.pct(base + x * span);
        let r = match &todo {
            Todo::Verify => align::verify(core, &out, l0, None, use_ == "align", on).await,
            Todo::Only(v) => align::run(core, &out, l0, None, Some(v), on).await,
            _ => align::run(core, &out, l0, None, None, on).await,
        };
        match r {
            Ok((l, report)) => {
                tracing::info!("对歌词时间：{}", serde_json::to_string(&report).unwrap_or_default());
                ly = Some(l);
            }
            Err(e) => {
                tracing::warn!("本机对时间没成：{e:#}");
                // 外面给的、已经确认对得上的逐行时间（只是想再对到每个字）照旧用；只有文字的、时间没核对过或者有不确定的行的，才只放文字
                let keep = todo == Todo::All && state == FitState::Ready && ly.as_ref().is_some_and(|l| l.timing.timed());
                if !keep {
                    note = Some(tr!("歌词时间没对成，只放了歌词文字"));
                    if let Some(l) = ly.as_mut() {
                        l.drop_times();
                    }
                }
            }
        }
    }

    // 3. 写入歌曲信息
    k += 1;
    rep.step(k, n, tr!("写入歌曲信息"));
    let mut covers: Vec<String> = vec![];
    if let Some(c) = opts.cover.clone() {
        covers.push(c);
    }
    covers.extend(p.id.covers.iter().map(|c| c.src.clone()));
    let mut cover = None;
    for c in covers {
        match cover_bytes(core, &c, &work).await {
            Ok(b) => {
                cover = Some(b);
                break;
            }
            Err(e) => tracing::info!("封面 {c} 用不了：{e:#}"),
        }
    }
    let page = if a.page.is_empty() { a.url.clone() } else { a.page.clone() };
    let plain = ly.as_ref().map(|l| l.plain()).filter(|t| !t.trim().is_empty());
    tags::write(&out, &tags::Tags { meta: &meta, cover, lyrics: plain, video, comment: page })?;
    // 带时间的歌词文件：内容先备好，等真的加进「音乐」以后才写到素材旁边。
    // 原来在这里就写了：后面那一步没成、被取消时它留在那儿；「改了再加」没成时，上一次的那份已经被这次的盖掉了
    let ttml_text = match ly.as_ref().filter(|l| l.timing.timed()) {
        Some(l) => Some(lyrics::ttml::write(l, &lyrics::ttml::Meta { title: meta.title.clone(), artist: meta.artist.clone(), album: meta.album.clone(), apple_music_id: meta.apple_music_id.clone(), isrc: meta.isrc.clone() })?),
        None => None,
    };

    // 4. 加进「音乐」：这一步开始就做完，不响应取消（另起一个任务做，取消只是不再等它）
    k += 1;
    rep.step(k, n, tr!("加进「音乐」"));
    rep.pct(span * (k - 1) as f64);
    // （M2）先在后台打开「音乐」再查权限（没开时查不出来）。还没问过：系统会弹窗问，任务标上在等用户点，回来清掉
    host.launch().await;
    let asking = host.permission().await == Perm::Ask;
    if asking {
        rep.wait(Some("perm"));
    }
    // 交给「音乐」、留不留我们这份文件、写歌词文件、记下「加过了」，整个放在另起的任务里做完：
    // 这个任务在这一步被取消（界面上「停止」是灰的，但取消是异步的，上一步快结束时点的到这里才生效；手机、本机接口没有这层限制）
    // 只是不再等它。原来另起的只有交给「音乐」那一下：一取消，准备好的文件马上被删，「音乐」还在读它；歌进了「音乐」，素材上却没有「加过了」
    let timing = ly.as_ref().map(|l| l.timing).unwrap_or_default();
    let (h, core2, out2, asset_path, meta2, form2) = (host.clone(), core.clone(), out.clone(), a.path.clone(), meta.clone(), form.clone());
    let fin = tokio::spawn(async move {
        // 文件名占到这一步做完
        let _out_name = out_name;
        let (pid, path, via_folder) = match h.add(out2.clone(), PLAYLIST.to_string(), video).await {
            Ok(r) => {
                // 「音乐」没说文件在哪：可能就是直接用我们这份，留着（不确定的时候不删）
                let same = r.location.as_deref().is_none_or(|l| same_file(l, &out2));
                if same {
                    part.keep();
                } else {
                    // 「音乐」复制了一份进自己的媒体文件夹：我们这份不要了（Partial 丢掉时删）
                    drop(part);
                }
                (Some(r.persistent_id), r.location.or(Some(out2.clone())), false)
            }
            Err(e) if e.downcast_ref::<NotAllowed>().is_some() => {
                let dir = h.auto_add_dir().filter(|d| d.is_dir()).ok_or_else(|| anyhow!(tr!("Captae 没被允许控制「音乐」，也找不到「自动添加到音乐」文件夹。到「系统设置 › 隐私与安全性 › 自动化」里允许 Captae 控制「音乐」再试")))?;
                let to = crate::util::unique_path(dir.join(out2.file_name().unwrap()));
                if std::fs::rename(&out2, &to).is_err() {
                    std::fs::copy(&out2, &to).with_context(|| tr!("放不进「自动添加到音乐」文件夹"))?;
                }
                drop(part);
                (None, Some(to), true)
            }
            // （M2）原因要写进这一句：任务的报错只取最外面一层（tasks.rs 的 `e.to_string()`），用 context 包的话「『音乐』那边有窗口在等」这类说明用户看不到
            Err(e) => return Err(anyhow!(tr!("没加进「音乐」：{err}", err = format!("{e:#}")))),
        };
        // 歌已经加进去了：歌词文件写不成不算这次失败（「音乐」里那首带着纯文本歌词），只是没有带时间的那一份
        let ttml = ttml_text.and_then(|x| {
            let to = ttml_path(&asset_path, path.as_deref().unwrap_or(&out2));
            match std::fs::write(&to, x) {
                Ok(()) => Some(to),
                Err(e) => {
                    tracing::warn!("{}", tr!("歌词文件写不进去：{path}", path = format!("{}（{e}）", to.display())));
                    None
                }
            }
        });
        let rec = MusicAdded { persistent_id: pid.clone(), at: crate::util::now_ms(), form: form2, title: meta2.title.clone(), artist: meta2.artist.clone(), album: meta2.album.clone(), timing, ttml: ttml.clone(), via_folder };
        core2.lib.cache_set(asset_id, "music", &serde_json::to_string(&rec)?)?;
        Ok((pid, path, via_folder, ttml))
    });
    let fin = fin.await;
    if asking {
        rep.wait(None);
    }
    let (pid, path, via_folder, ttml) = fin.map_err(|e| anyhow!("{e}"))??;
    rep.pct(1.0);
    Ok(MusicDone {
        persistent_id: pid,
        title: meta.title,
        artist: meta.artist,
        album: meta.album,
        identified_by: p.id.by,
        lyrics_source: ly.as_ref().map(|l| l.source),
        lyrics_timing: timing,
        ttml,
        via_folder,
        path,
        trimmed: trim.map(|t| [t.start, t.end]),
        note,
    })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests;
