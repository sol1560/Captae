//! M3U8 流媒体下载。
//!
//! 1. 读主播放列表，列出清晰度（界面上的「有 4 种清晰度可选」）
//! 2. 读选中清晰度的分片列表，8 路并发下载，每片最多重试 3 次（分片条 s0..s4 的状态来源）
//! 3. AES-128 加密的分片在内存里解密后落盘
//! 4. 按顺序拼接（TS 直接拼；fMP4 先写 init 段），再用 ffmpeg 无损封装成 MP4（没有 ffmpeg 时用 `remux.rs`）
//!
//! 已经下好的分片留在工作目录里，暂停、重试、崩溃重启后都不会重下。

use super::{Ctx, MediaInfo, Output, SpeedMeter};
use crate::errors::{self, ErrorCode, Failure};
use crate::login::Jar;
use crate::model::{SegState, Variant};
use crate::playlist;
use crate::tr;
use crate::tools::Tool;
use crate::util::{clock, mb};
use aes::cipher::{block_padding::Pkcs7, inout::InOutBuf, BlockDecryptMut, KeyIvInit};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use url::Url;

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

/// 默认并发分片数；实际按设置里的「下载加速」（4 / 8 / 16）走，见 `parallel()`。
pub const PARALLEL: usize = 8;

/// 设置里的线程数 → 同时下几个分片。
pub fn parallel(threads: u32) -> usize {
    (threads as usize).clamp(2, 16)
}
pub const MAX_TRIES: u8 = 3;

// 远端给的列表和正文的上限（2026-10 安全扫描 F6：一份几 MB 的列表、一个发不完的回应能把内存撑爆）
/// 列表正文最多读多少。实际的列表：10 小时、2 秒一段、每段带 1 KB 签名的地址，约 18 MB
pub const MAX_PLAYLIST: usize = 32 << 20;
/// 一条地址（分段、密钥、初始化分片，拼成完整地址以后）最多多长。带签名的地址实际 1–3 KB
pub const MAX_URI: usize = 8192;
/// 一份分段列表最多多少段（1 秒一段也有 27 小时）
pub const MAX_SEGMENTS: usize = 100_000;
/// 一份分段列表里所有地址加起来最多多少字节
const MAX_URI_TOTAL: usize = 64 << 20;
/// 主列表最多认多少路清晰度
const MAX_VARIANTS: usize = 1000;
/// 一个分段的正文最多多大。边下边解密边写盘，内存里只有几百 KB（2026-12-08 安全扫描 F4：原来整段读进内存再解密一份，
/// 16 段同时下、每段 500 MB 就是十几 GB）
const MAX_SEGMENT: usize = 512 << 20;
/// 密钥（AES-128 是 16 字节）、初始化分片的正文上限
const MAX_KEY: usize = 4096;
const MAX_INIT: usize = 64 << 20;

fn too_big(what: &str, url: &str) -> Failure {
    Failure::new(ErrorCode::NoMedia, tr!("这个 M3U8 列表大得不正常，Captae 不读"), format!("{what}: {url}")).with_reason("playlist_too_big")
}

/// 读正文，超过 `limit` 就停下报错（不把一个发不完的回应整个读进内存）
async fn read_limited(resp: reqwest::Response, limit: usize, url: &str) -> Result<Vec<u8>> {
    use futures_util::StreamExt;
    if resp.content_length().is_some_and(|n| n > limit as u64) {
        return Err(too_big("body over limit", url).into());
    }
    let mut out = Vec::new();
    let mut s = resp.bytes_stream();
    while let Some(c) = s.next().await {
        let c = c.map_err(|e| errors::from_reqwest(&e, url))?;
        if out.len() + c.len() > limit {
            return Err(too_big("body over limit", url).into());
        }
        out.extend_from_slice(&c);
    }
    Ok(out)
}

/// 读正文的前 `n` 字节，多的不要（不报错）
async fn read_up_to(resp: reqwest::Response, n: usize, url: &str) -> Result<Vec<u8>> {
    use futures_util::StreamExt;
    let mut out = Vec::new();
    let mut s = resp.bytes_stream();
    while out.len() < n {
        let Some(c) = s.next().await else { break };
        let c = c.map_err(|e| errors::from_reqwest(&e, url))?;
        let take = (n - out.len()).min(c.len());
        out.extend_from_slice(&c[..take]);
    }
    Ok(out)
}

/// 这条分段列表的分片目录：`<数据目录>/work/hls-<链接的 SHA-256 前 32 位>`
pub fn work_dir(paths: &crate::config::Paths, media_url: &str) -> PathBuf {
    paths.work.join(format!("hls-{}", crate::util::url_digest(media_url)))
}

/// 0.5.0 及以前的名字（FNV-1a，可以构造出同名的另一条链接，2026-10 安全扫描 F13、F14）：不再用，碰到就删
pub(crate) fn legacy_work_dir(paths: &crate::config::Paths, media_url: &str) -> PathBuf {
    paths.work.join(format!("hls-{}", crate::util::url_key(media_url)))
}

/// 认领分片目录：里面记着是哪条链接的（`owner.json`）。是自己的（暂停后继续、重开 Captae）留着接着用；
/// 不是（没有记号、记的是别的链接）整个清空再用，里面的分片不当成自己下好的。
/// 公开是给端到端测试用的（tests/e2e.rs 要摆出「这条列表下到一半」的样子）
#[doc(hidden)]
pub async fn claim_work(work: &Path, media_url: &str, audio_url: Option<&str>) -> Result<()> {
    let owner = serde_json::json!({"media": media_url, "audio": audio_url}).to_string();
    let mark = work.join("owner.json");
    if tokio::fs::read_to_string(&mark).await.ok().as_deref() == Some(owner.as_str()) {
        return Ok(());
    }
    if tokio::fs::try_exists(work).await.unwrap_or(false) {
        tokio::fs::remove_dir_all(work).await?;
    }
    tokio::fs::create_dir_all(work).await?;
    tokio::fs::write(&mark, owner).await?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub method: String,
    pub uri: Option<String>,
    pub iv: Option<[u8; 16]>,
    /// KEYFORMAT（Widevine / FairPlay / PlayReady 的 DRM 会写在这里）
    pub keyformat: Option<String>,
}

/// fMP4 的初始化分片（`#EXT-X-MAP`）。`range` 是 (长度, 偏移)：Apple 的示例流整个视频是一个 main.mp4，
/// 初始化分片只是开头几百字节（`BYTERANGE="719@0"`），不带 Range 去下就会把整个文件当初始化分片下一遍
#[derive(Debug, Clone, PartialEq)]
pub struct Init {
    pub uri: String,
    pub range: Option<(u64, u64)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub uri: String,
    pub dur: f64,
    pub seq: u64,
    /// 各段共用一份（一把密钥管很多段；原来每段各存一份，密钥地址很长时内存按段数翻倍）
    pub key: Option<Arc<Key>>,
    /// 在文件里的位置：(开头, 结尾)，不含结尾那个字节
    pub range: Option<(u64, u64)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Media {
    pub segments: Vec<Segment>,
    pub map: Option<Init>,
    pub endlist: bool,
    /// `#EXT-X-TARGETDURATION`：每段最长几秒（录直播时据此决定多久重新读一次列表）
    pub target: Option<f64>,
}

impl Media {
    pub fn duration(&self) -> f64 {
        self.segments.iter().map(|s| s.dur).sum()
    }
}

fn join(base: &Url, u: &str) -> String {
    base.join(u).map(|x| x.to_string()).unwrap_or_else(|_| u.to_string())
}

/// 解析 `KEY="value",KEY2=value` 形式的属性列表。
pub fn attrs(s: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut rest = s;
    while !rest.is_empty() {
        let Some(eq) = rest.find('=') else { break };
        let k = rest[..eq].trim().trim_start_matches(',').trim().to_string();
        rest = &rest[eq + 1..];
        let v;
        if let Some(r) = rest.strip_prefix('"') {
            let end = r.find('"').unwrap_or(r.len());
            v = r[..end].to_string();
            rest = r.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(',').unwrap_or(rest.len());
            v = rest[..end].to_string();
            rest = &rest[end..];
        }
        rest = rest.trim_start_matches(',');
        m.insert(k, v);
    }
    m
}

pub fn is_master(text: &str) -> bool {
    text.contains("#EXT-X-STREAM-INF")
}

/// 列表里写的秒数，写得不对的当成没写（有的直播列表写 `#EXTINF:-1`）
fn secs(s: &str) -> Option<f64> {
    s.trim().parse().ok().filter(|x| playlist::good_secs(*x))
}

/// 一种清晰度的预估大小（MB，两位小数）：码率（bit/s）× 时长
pub(crate) fn size_mb(bps: f64, secs: f64) -> f64 {
    (bps * secs / 8.0 / 1e6 * 100.0).round() / 100.0
}

pub fn parse_master(text: &str, base: &Url) -> Vec<Variant> {
    let mut audio_groups: HashMap<String, String> = HashMap::new();
    // 太长的行不要（MAX_URI）；清晰度最多认 MAX_VARIANTS 路
    for l in text.lines().filter(|l| l.len() <= MAX_URI * 2) {
        if let Some(a) = l.strip_prefix("#EXT-X-MEDIA:") {
            let a = attrs(a);
            if a.get("TYPE").map(String::as_str) == Some("AUDIO") {
                if let (Some(g), Some(u)) = (a.get("GROUP-ID"), a.get("URI").filter(|_| audio_groups.len() < MAX_VARIANTS)) {
                    let is_default = a.get("DEFAULT").map(String::as_str) == Some("YES");
                    if is_default || !audio_groups.contains_key(g) {
                        audio_groups.insert(g.clone(), join(base, u));
                    }
                }
            }
        }
    }
    let mut out = vec![];
    let mut pending: Option<HashMap<String, String>> = None;
    for l in text.lines().map(str::trim) {
        if let Some(a) = l.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(attrs(a));
        } else if !l.is_empty() && !l.starts_with('#') {
            if let Some(a) = pending.take() {
                let uri = join(base, l);
                if uri.len() > MAX_URI || out.len() >= MAX_VARIANTS {
                    continue;
                }
                let bw: f64 = a.get("AVERAGE-BANDWIDTH").or(a.get("BANDWIDTH")).and_then(|b| b.parse().ok()).map(playlist::rate).unwrap_or(0.0);
                let res = a.get("RESOLUTION").cloned().unwrap_or_default();
                // 清晰度按短边叫：竖屏的 1080×1920 是 1080p，不是 1920p
                let mut wh = res.split('x').map(|x| x.trim().parse::<u32>().ok());
                let (w, h) = (wh.next().flatten(), wh.next().flatten());
                let h = match (w, h) {
                    (Some(w), Some(h)) => Some(w.min(h)),
                    (_, h) => h,
                };
                out.push((playlist::Level { side: h, bps: bw }, Variant {
                    r: res.replace('x', "×"),
                    p: h.map(|h| format!("{h}p")).unwrap_or_else(|| format!("{} kbps", (bw / 1000.0).round())),
                    b: (bw / 1e6 * 10.0).round() / 10.0,
                    mb: 0.0,
                    bps: bw,
                    uri,
                    audio: a.get("AUDIO").and_then(|g| audio_groups.get(g).cloned()),
                }));
            }
        }
    }
    // 清晰度从高到低；同一档保留码率高的
    out.sort_by(|a, b| playlist::better(a.0, b.0));
    let mut seen = std::collections::HashSet::new();
    out.into_iter().map(|(_, v)| v).filter(|v| seen.insert(v.p.clone())).collect()
}

/// `长度@偏移`，偏移可以不写。长度是 0 的也算写得不对（没有这样的分段，按 0 去要会多要一个字节）
fn byte_range(s: &str) -> Option<(u64, Option<u64>)> {
    let (len, off) = match s.split_once('@') {
        Some((a, b)) => (a, Some(b.trim().parse().ok()?)),
        None => (s, None),
    };
    Some((len.trim().parse().ok().filter(|n| *n > 0)?, off))
}

pub fn parse_media(text: &str, base: &Url) -> Result<Media> {
    if !text.trim_start().starts_with("#EXTM3U") {
        let head: String = text.trim_start().chars().take(200).collect();
        return Err(Failure::new(ErrorCode::NoMedia, tr!("这个地址不是有效的 M3U8 列表"), format!("not an M3U8 playlist ({base}): {head}")).into());
    }
    let mut m = Media::default();
    let mut seq: u64 = 0;
    let mut key: Option<Arc<Key>> = None;
    let mut dur: Option<f64> = None;
    let mut range: Option<(u64, Option<u64>)> = None;
    // BYTERANGE 不写偏移时，接着同一个文件上一段的末尾
    let mut next_off: HashMap<String, u64> = HashMap::new();
    // 上限（文件开头的 MAX_*）：一条地址多长、多少段、地址加起来多少。过了就整份不要，不悄悄截掉一半
    let mut uri_total = 0usize;
    let fits = |u: &str| if u.len() > MAX_URI { Err(too_big("uri over limit", base.as_str())) } else { Ok(()) };
    // 位置、序号写得不对，或者大到 64 位装不下：不猜，整份不要
    let broken = |l: &str| Failure::new(ErrorCode::NoMedia, tr!("这个地址不是有效的 M3U8 列表"), format!("bad number in playlist ({base}): {}", l.chars().take(200).collect::<String>()));
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            seq = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = l.strip_prefix("#EXT-X-TARGETDURATION:") {
            m.target = secs(v);
        } else if let Some(v) = l.strip_prefix("#EXT-X-KEY:") {
            let a = attrs(v);
            let method = a.get("METHOD").cloned().unwrap_or_default();
            key = if method == "NONE" {
                None
            } else {
                let iv = a.get("IV").and_then(|s| {
                    let h = s.trim_start_matches("0x").trim_start_matches("0X");
                    let b = hex::decode(format!("{h:0>32}")).ok()?;
                    b.try_into().ok()
                });
                let uri = a.get("URI").map(|u| join(base, u));
                fits(uri.as_deref().unwrap_or(""))?;
                Some(Arc::new(Key { method, uri, iv, keyformat: a.get("KEYFORMAT").cloned().filter(|k| k.len() <= MAX_URI) }))
            };
        } else if let Some(v) = l.strip_prefix("#EXT-X-MAP:") {
            let a = attrs(v);
            fits(&a.get("URI").map(|u| join(base, u)).unwrap_or_default())?;
            let range = match a.get("BYTERANGE") {
                Some(r) => {
                    let (len, off) = byte_range(r).ok_or_else(|| broken(l))?;
                    let (start, end) = playlist::span(len, off, 0).ok_or_else(|| broken(l))?;
                    Some((end - start, start))
                }
                None => None,
            };
            m.map = a.get("URI").map(|u| Init { uri: join(base, u), range });
        } else if let Some(v) = l.strip_prefix("#EXTINF:") {
            dur = v.split(',').next().and_then(secs);
        } else if let Some(v) = l.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(byte_range(v).ok_or_else(|| broken(l))?);
        } else if l == "#EXT-X-ENDLIST" {
            m.endlist = true;
        } else if !l.is_empty() && !l.starts_with('#') {
            let uri = join(base, l);
            fits(&uri)?;
            uri_total += uri.len();
            if m.segments.len() >= MAX_SEGMENTS || uri_total > MAX_URI_TOTAL {
                return Err(too_big("too many segments", base.as_str()).into());
            }
            let range = match range.take() {
                Some((len, off)) => {
                    let (start, end) = playlist::span(len, off, next_off.get(&uri).copied().unwrap_or(0)).ok_or_else(|| broken(l))?;
                    next_off.insert(uri.clone(), end);
                    Some((start, end))
                }
                None => None,
            };
            m.segments.push(Segment { uri, dur: dur.take().unwrap_or(0.0), seq, key: key.clone(), range });
            seq = seq.checked_add(1).ok_or_else(|| broken(l))?;
        }
    }
    Ok(m)
}

/// 发请求的地方都带上 `jar`：插件或登录存储给的 cookies，按每个请求的地址挑（不会把网站的 cookie 发给别的 CDN）
async fn fetch_text(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<String> {
    let mut r = http.get(url);
    for (k, v) in headers {
        r = r.header(k, v);
    }
    r = jar.apply(r, url, headers);
    let resp = r.send().await.map_err(|e| errors::from_reqwest(&e, url))?;
    if !resp.status().is_success() {
        return Err(errors::http_status(resp.status().as_u16(), url).into());
    }
    Ok(String::from_utf8_lossy(&read_limited(resp, MAX_PLAYLIST, url).await?).into_owned())
}

fn live_failure(url: &str) -> Failure {
    Failure::new(ErrorCode::Live, tr!("这是正在进行的直播"), format!("M3U8 has no #EXT-X-ENDLIST: {url}"))
}

/// 加密方式、KEYFORMAT 是不是 DRM（Widevine、PlayReady、FairPlay、CENC 的 SAMPLE-AES）。AES-128 不算（自己能解）
pub fn drm_key(method: &str, keyformat: Option<&str>) -> bool {
    let m = method.to_ascii_uppercase();
    let kf = keyformat.unwrap_or("").to_ascii_lowercase();
    matches!(m.as_str(), "SAMPLE-AES" | "SAMPLE-AES-CTR" | "SAMPLE-AES-CENC" | "ISO-23001-7")
        || kf.contains("edef8ba9-79d6-4ace-a3c8-27dcd51d21ed")
        || kf.contains("9a04f079-9840-4286-ab92-e65be0885f95")
        || kf.contains("com.microsoft.playready")
        || kf.contains("com.apple.streamingkeydelivery")
        || kf.contains("com.widevine")
}

/// 分段列表或主列表里有 DRM 的密钥：读取时就说清楚，免得用户选了清晰度、点了下载才发现（FIXES 第 19 项）
fn drm_in(master: Option<&str>, media: &Media) -> Option<String> {
    for l in master.unwrap_or("").lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("#EXT-X-SESSION-KEY:") {
            let a = attrs(v);
            if drm_key(a.get("METHOD").map(String::as_str).unwrap_or(""), a.get("KEYFORMAT").map(String::as_str)) {
                return Some(format!("EXT-X-SESSION-KEY: {v}"));
            }
        }
    }
    media.segments.iter().filter_map(|s| s.key.as_ref()).find(|k| drm_key(&k.method, k.keyformat.as_deref())).map(|k| format!("EXT-X-KEY: METHOD={} KEYFORMAT={}", k.method, k.keyformat.as_deref().unwrap_or("")))
}

fn drm_failure(url: &str, why: String) -> Failure {
    Failure::new(ErrorCode::Drm, tr!("这个视频受版权保护（DRM），Captae 不能下载"), format!("{why} ({url})"))
}

/// 网站私有加密、下下来是花的 HLS（GitHub issue #20）：列表里没有 EXT-X-KEY，看列表认不出，只能看地址。是哪一家，不是回 None。
/// 认法和插件的 `extension/lib/sniff.js` 的 `scrambledHls` 一样（两边用同一组例子，改一边要改另一边）：
/// 央视网的高清（主机名里有 cntv、cctv 这一段，路径以 `/asp/h5e/`、`/asp/enc/`、`/asp/enc2/` 开头；不加密的是 `/asp/hls/`，只有 270p）。
/// 画面数据是打乱的，网页播放器自己解开再放；解开等于绕开网站的保护（DESIGN 第 5 节），不做
pub fn scrambled(url: &str) -> Option<&'static str> {
    let u = Url::parse(url).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    let labels: Vec<&str> = host.split('.').collect();
    // 「cntv.」「cctv.」这一段后面还要有东西（和 sniff.js 的 /(^|\.)(cntv|cctv)\./ 一样）
    let cctv = labels[..labels.len().saturating_sub(1)].iter().any(|l| *l == "cntv" || *l == "cctv");
    let enc = u.path().to_ascii_lowercase().strip_prefix("/asp/").and_then(|r| r.split_once('/')).is_some_and(|(seg, _)| seg == "h5e" || seg.strip_prefix("enc").is_some_and(|n| n.chars().all(|c| c.is_ascii_digit())));
    (cctv && enc).then_some("cctv")
}

fn scrambled_failure(url: &str) -> Option<Failure> {
    scrambled(url).map(|who| {
        Failure::new(ErrorCode::Drm, tr!("央视网的高清画面是加密的，下下来会花屏，Captae 不能下载。把节目的网页链接粘进来，可以下画质低一些、能正常播放的版本"), format!("scrambled HLS ({who}): {url}"))
    })
}

/// 读一个列表：是主列表就接着读第一路（码率最高的），返回分段列表。给直播判断、试看片段判断用
pub(crate) async fn media_of(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>) -> Result<Media> {
    let jar = Jar::default();
    let text = fetch_text(http, url, headers, &jar).await?;
    if !is_master(&text) {
        return parse_media(&text, &Url::parse(url)?);
    }
    let vars = parse_master(&text, &Url::parse(url)?);
    let v = vars.first().ok_or_else(|| anyhow!("master playlist has no variants"))?;
    parse_media(&fetch_text(http, &v.uri, headers, &jar).await?, &Url::parse(&v.uri)?)
}

pub struct Probe {
    pub variants: Vec<Variant>,
    /// 只有一个清晰度时直接给出分片列表地址
    pub media_url: Option<String>,
    pub info: MediaInfo,
    /// 正在直播（分段列表没有结尾）。只有 `probe_live` 的 `record_live` 为真时才会读到
    pub live: bool,
}

pub async fn probe(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<Probe> {
    probe_live(http, url, headers, jar, false).await
}

/// 同 `probe`；`record_live` 为真时，正在直播的列表不报错，返回 `live: true`（从现在开始录）
pub async fn probe_live(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar, record_live: bool) -> Result<Probe> {
    // 下下来是花的（央视网的高清，issue #20）：不去读，直接说清楚
    if let Some(f) = scrambled_failure(url) {
        return Err(f.into());
    }
    let base = Url::parse(url)?;
    let text = fetch_text(http, url, headers, jar).await?;
    if !is_master(&text) {
        let m = parse_media(&text, &base)?;
        if let Some(why) = drm_in(None, &m) {
            return Err(drm_failure(url, why).into());
        }
        if !m.endlist && !record_live {
            return Err(live_failure(url).into());
        }
        let live = !m.endlist;
        let d = (!live).then(|| m.duration());
        return Ok(Probe { variants: vec![], media_url: Some(url.to_string()), info: MediaInfo { duration: d, live_status: live.then(|| "is_live".into()), ..Default::default() }, live });
    }
    let mut vars = parse_master(&text, &base);
    if vars.is_empty() {
        return Err(Failure::new(ErrorCode::NoMedia, tr!("没有找到可下载的清晰度"), format!("master playlist has no variants: {url}")).into());
    }
    // 读最高清晰度的分片列表来得到时长，用于估算各清晰度大小
    let top = fetch_text(http, &vars[0].uri, headers, jar).await?;
    let m = parse_media(&top, &Url::parse(&vars[0].uri)?)?;
    if let Some(why) = drm_in(Some(&text), &m) {
        return Err(drm_failure(url, why).into());
    }
    if !m.endlist && !record_live {
        return Err(live_failure(url).into());
    }
    let h = vars[0].p.trim_end_matches('p').parse().ok();
    if !m.endlist {
        // 直播没有总时长，各清晰度的大小估不出来（显示成 0）
        return Ok(Probe { variants: vars, media_url: None, info: MediaInfo { height: h, live_status: Some("is_live".into()), ..Default::default() }, live: true });
    }
    let d = m.duration();
    // 按原始码率算、留两位小数：原来先把码率舍到 0.1 Mbps、结果再取整到 MB，短片段两档会算成一样大（0.94 / 0.43 Mbps 的 10 秒都成了 1 MB）
    for v in &mut vars {
        v.mb = size_mb(v.bps, d);
    }
    Ok(Probe { variants: vars, media_url: None, info: MediaInfo { duration: Some(d), height: h, ..Default::default() }, live: false })
}

/// 一块一块地解 AES-128-CBC：来多少解多少，只把最后一个分组留到收尾时去掉填充
struct Decryptor {
    dec: Aes128CbcDec,
    pend: Vec<u8>,
}

impl Decryptor {
    fn new(key: &[u8; 16], iv: &[u8; 16]) -> Decryptor {
        Decryptor { dec: Aes128CbcDec::new(key.into(), iv.into()), pend: vec![] }
    }

    /// 又来了一块密文，返回能确定不是结尾的那些明文
    fn push(&mut self, data: &[u8]) -> Vec<u8> {
        self.pend.extend_from_slice(data);
        let full = self.pend.len().saturating_sub(1) / 16 * 16;
        let rest = self.pend.split_off(full);
        let mut out = std::mem::replace(&mut self.pend, rest);
        let (blocks, _) = InOutBuf::from(&mut out[..]).into_chunks();
        self.dec.decrypt_blocks_inout_mut(blocks);
        out
    }

    /// 都来齐了：解最后一个分组，去掉填充
    fn finish(mut self) -> Result<Vec<u8>> {
        let n = self.dec.decrypt_padded_mut::<Pkcs7>(&mut self.pend).map_err(|_| anyhow!(tr!("分片解密失败")))?.len();
        self.pend.truncate(n);
        Ok(self.pend)
    }
}

fn seq_iv(seq: u64) -> [u8; 16] {
    let mut iv = [0u8; 16];
    iv[8..].copy_from_slice(&seq.to_be_bytes());
    iv
}

struct Shared {
    keys: Mutex<HashMap<String, [u8; 16]>>,
    bytes: Mutex<f64>,
    /// 最后一个一直没下好的分片的原因（错误分类用）
    last_err: Mutex<Option<String>>,
}

/// 下一个分段到 `to`（边下边解密边写），返回写了多少字节。没下好时把写了一半的 `to` 删掉
async fn fetch_segment(http: &reqwest::Client, seg: &Segment, headers: &BTreeMap<String, String>, jar: &Jar, sh: &Shared, to: &Path) -> Result<u64> {
    let r = fetch_segment_into(http, seg, headers, jar, sh, to).await;
    if r.is_err() {
        let _ = tokio::fs::remove_file(to).await;
    }
    r
}

/// 这一段的密钥（同一把只取一次，几段同时要的等第一段取回来）
async fn segment_key(http: &reqwest::Client, seg: &Segment, headers: &BTreeMap<String, String>, jar: &Jar, sh: &Shared) -> Result<Option<Decryptor>> {
    let Some(k) = &seg.key else { return Ok(None) };
    if k.method != "AES-128" {
        // 分片的报错最后按文字归类（seg_failure）：中文认「可能是 DRM」，各种语言都认得说法里的 SAMPLE-AES。
        // DRM 的密钥在读取信息时就拦下了（drm_in），走到这里的很少
        bail!("{}", tr!("不支持的加密方式 {method}（可能是 DRM 保护的视频）", method = k.method));
    }
    let ku = k.uri.clone().ok_or_else(|| anyhow!(tr!("缺少密钥地址")))?;
    let mut cache = sh.keys.lock().await;
    let key = match cache.get(&ku) {
        Some(k) => *k,
        None => {
            let mut r = http.get(&ku);
            for (hk, hv) in headers {
                r = r.header(hk, hv);
            }
            r = jar.apply(r, &ku, headers);
            let b = tokio::time::timeout(IDLE, async { read_limited(r.send().await?, MAX_KEY, &ku).await }).await.map_err(|_| anyhow!(tr!("连接超时")))??;
            let arr: [u8; 16] = b.as_slice().try_into().map_err(|_| anyhow!(tr!("密钥长度不对")))?;
            cache.insert(ku, arr);
            arr
        }
    };
    Ok(Some(Decryptor::new(&key, &k.iv.unwrap_or_else(|| seq_iv(seg.seq)))))
}

/// 只限制「连上并拿到响应头」和「两次收到数据的间隔」，不限制整段下载的总时长：
/// 大分片在多路并发、网速一般时要下很久，总超时会把正常下载当成失败反复重试。
const IDLE: std::time::Duration = std::time::Duration::from_secs(30);

async fn fetch_segment_into(http: &reqwest::Client, seg: &Segment, headers: &BTreeMap<String, String>, jar: &Jar, sh: &Shared, to: &Path) -> Result<u64> {
    // 先拿密钥：正文一来就能解
    let mut dec = segment_key(http, seg, headers, jar, sh).await?;
    let mut r = http.get(&seg.uri);
    for (k, v) in headers {
        r = r.header(k, v);
    }
    r = jar.apply(r, &seg.uri, headers);
    if let Some((start, end)) = seg.range {
        r = r.header("Range", format!("bytes={start}-{}", end - 1));
    }
    let resp = tokio::time::timeout(IDLE, r.send()).await.map_err(|_| anyhow!(tr!("连接超时")))??;
    if !resp.status().is_success() {
        bail!("HTTP {}", resp.status().as_u16());
    }
    // 说了范围，服务器不认、从头回整个文件（200）：自己挑出要的那几个字节，挑够了就不再往下读
    let whole = seg.range.filter(|_| resp.status() == reqwest::StatusCode::OK);
    let mut f = tokio::io::BufWriter::with_capacity(256 << 10, tokio::fs::File::create(to).await?);
    let mut stream = resp.bytes_stream();
    use futures_util::StreamExt;
    let (mut got, mut wrote) = (0usize, 0u64);
    let mut counted = 0.0;
    let res: Result<()> = async {
        while let Some(c) = tokio::time::timeout(IDLE, stream.next()).await.map_err(|_| anyhow!(tr!("30 秒没有收到数据")))? {
            let mut c = c?;
            let pos = got as u64;
            got += c.len();
            if got > MAX_SEGMENT {
                bail!("segment over {} MB", MAX_SEGMENT >> 20);
            }
            if let Some((start, end)) = whole {
                if pos >= end {
                    break;
                }
                c = c.slice(playlist::keep(pos, c.len(), start, end));
            }
            counted += c.len() as f64;
            *sh.bytes.lock().await += c.len() as f64;
            match dec.as_mut() {
                Some(d) => {
                    let p = d.push(&c);
                    f.write_all(&p).await?;
                    wrote += p.len() as u64;
                }
                None => {
                    f.write_all(&c).await?;
                    wrote += c.len() as u64;
                }
            }
        }
        if let Some(d) = dec.take() {
            let p = d.finish()?;
            f.write_all(&p).await?;
            wrote += p.len() as u64;
        }
        if whole.is_some_and(|(start, _)| got as u64 <= start) {
            bail!("HTTP 416");
        }
        f.flush().await?;
        Ok(())
    }
    .await;
    if let Err(e) = res {
        // 这次没下完，已经算进进度里的字节退回去，重试时再算
        *sh.bytes.lock().await -= counted;
        return Err(e);
    }
    Ok(wrote)
}

/// 下载一个分片列表里的所有分片，更新 job.segs[offset..]。返回每个分片的本地路径。
/// 第二个返回值：最后一个一直没下好的分片的原因（都下好了就是 None）。
async fn download_segments(ctx: &Ctx, media: &Media, dir: &Path, offset: usize, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<(Vec<PathBuf>, Option<String>)> {
    tokio::fs::create_dir_all(dir).await?;
    let n = media.segments.len();
    let paths: Vec<PathBuf> = (0..n).map(|i| dir.join(format!("{i:05}.seg"))).collect();
    // 已有的分片直接算完成
    let mut todo = vec![];
    ctx.h.update(|j| {
        for (i, p) in paths.iter().enumerate() {
            if p.exists() {
                j.segs[offset + i] = SegState::Done;
            } else if j.segs[offset + i] != SegState::Failed {
                j.segs[offset + i] = SegState::Wait;
            }
        }
    });
    let snap = ctx.h.snapshot();
    for (i, p) in paths.iter().enumerate() {
        if !p.exists() && snap.segs[offset + i] != SegState::Failed {
            todo.push(i);
        }
    }
    let sh = Arc::new(Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) });
    let sem = Arc::new(tokio::sync::Semaphore::new(parallel(ctx.settings.threads)));
    let mut set = tokio::task::JoinSet::new();
    for i in todo {
        let seg = media.segments[i].clone();
        let path = paths[i].clone();
        let (http, h, headers, jar, sh, sem) = (ctx.http.clone(), ctx.h.clone(), headers.clone(), jar.clone(), sh.clone(), sem.clone());
        set.spawn(async move {
            let _permit = sem.acquire_owned().await;
            h.update(|j| j.segs[offset + i] = SegState::Loading);
            let mut tries = h.snapshot().tries.get(offset + i).copied().unwrap_or(0);
            loop {
                let tmp = path.with_extension("part");
                let got = async {
                    fetch_segment(&http, &seg, &headers, &jar, &sh, &tmp).await?;
                    anyhow::Ok(tokio::fs::rename(&tmp, &path).await?)
                };
                let last_err = match got.await {
                    Ok(()) => {
                        h.update(|j| {
                            j.segs[offset + i] = SegState::Done;
                            if tries > 0 {
                                j.log(tr!("重新下载成功"));
                            }
                        });
                        return;
                    }
                    Err(e) => {
                        tracing::debug!("segment {i} failed: {e}");
                        e.to_string()
                    }
                };
                tries += 1;
                if tries >= MAX_TRIES {
                    h.update(|j| {
                        j.segs[offset + i] = SegState::Failed;
                        j.tries[offset + i] = tries;
                        j.error(tr!("第 {index} 段一直下载失败（{reason}）", index = offset + i + 1, reason = last_err));
                    });
                    *sh.last_err.lock().await = Some(format!("{} → {last_err}", seg.uri));
                    return;
                }
                h.update(|j| {
                    j.segs[offset + i] = SegState::Retrying;
                    j.tries[offset + i] = tries;
                    j.warn(tr!("网络不稳，第 {index} 段没下好，正在自动重新下载（{reason}）", index = offset + i + 1, reason = last_err));
                });
                tokio::time::sleep(std::time::Duration::from_millis(800 * tries as u64)).await;
                h.update(|j| j.segs[offset + i] = SegState::Loading);
            }
        });
    }
    // 进度汇报
    let total_segs = ctx.h.snapshot().segs.len().max(1);
    let est_total = ctx.h.snapshot().size;
    let mut meter = SpeedMeter::default();
    let mut last_pct_logged = 0usize;
    let done0 = ctx.h.snapshot().segs.iter().filter(|s| **s == SegState::Done).count();
    loop {
        tokio::select! {
            r = set.join_next() => { if r.is_none() { break; } }
            _ = tokio::time::sleep(std::time::Duration::from_millis(400)) => {}
        }
        let b = *sh.bytes.lock().await;
        let sp = meter.push(b);
        ctx.h.update(|j| {
            let done = j.segs.iter().filter(|s| **s == SegState::Done).count();
            // 分片大的时候按分片数算太跳，把正在下的字节也算进来，但不超过估计大小
            let by_segs = est_total * done as f64 / total_segs as f64;
            let by_bytes = (est_total * done0 as f64 / total_segs as f64 + mb(b)).min(est_total * 0.99);
            j.got = if done == total_segs { est_total } else { by_segs.max(by_bytes) };
            j.speed = mb(sp);
            let pct = done * 100 / total_segs;
            if pct / 25 > last_pct_logged / 25 && pct < 100 {
                j.log(tr!("已下载 {percent}%", percent = pct / 25 * 25));
            }
            last_pct_logged = pct;
        });
    }
    let why = sh.last_err.lock().await.clone();
    Ok((paths, why))
}

/// 分片一直没下好 → 错误码：带 HTTP 状态码的（403、404……）按状态码，其他算网络问题（界面上有「再试一次」）。
fn seg_failure(why: &str, url: &str) -> Failure {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"HTTP (\d{3})").unwrap());
    if let Some(st) = RE.captures(why).and_then(|c| c[1].parse::<u16>().ok()) {
        let mut f = errors::http_status(st, url);
        f.raw = why.to_string();
        return f;
    }
    let f = errors::classify(why, url);
    match f.code {
        ErrorCode::Unknown | ErrorCode::Network => Failure::new(ErrorCode::Network, tr!("有一小部分一直没下载成功，可以再试一次"), why),
        _ => f,
    }
}

/// 把 `p` 接在 `f` 后面（一块一块地抄，不整个读进内存）
async fn append(f: &mut tokio::fs::File, p: &Path) -> Result<u64> {
    let mut r = BufReader::with_capacity(1 << 20, tokio::fs::File::open(p).await?);
    Ok(tokio::io::copy_buf(&mut r, f).await?)
}

/// 分片按顺序写成一个文件。
async fn concat(paths: &[PathBuf], init: Option<&[u8]>, out: &Path) -> Result<()> {
    let mut f = tokio::fs::File::create(out).await?;
    if let Some(i) = init {
        f.write_all(i).await?;
    }
    for p in paths {
        append(&mut f, p).await?;
    }
    f.flush().await?;
    Ok(())
}

/// 下载选中的清晰度并生成 MP4。
pub async fn download(ctx: &Ctx, media_url: &str, audio_url: Option<&str>, out: &Path) -> Result<Output> {
    // 读取时已经拦过；这里再看一次：恢复回来的旧任务、子列表地址直接交进来的
    if let Some(f) = scrambled_failure(media_url) {
        return Err(f.into());
    }
    let req = ctx.h.snapshot().req;
    let headers = req.headers.clone();
    let jar = ctx.auth.jar();
    let media = parse_media(&fetch_text(&ctx.http, media_url, &headers, &jar).await?, &Url::parse(media_url)?)?;
    if media.segments.is_empty() {
        return Err(Failure::new(ErrorCode::NoMedia, tr!("分片列表是空的"), format!("no segments: {media_url}")).into());
    }
    let audio = match audio_url {
        Some(u) => Some(parse_media(&fetch_text(&ctx.http, u, &headers, &jar).await?, &Url::parse(u)?)?),
        None => None,
    };
    let nv = media.segments.len();
    let na = audio.as_ref().map(|a| a.segments.len()).unwrap_or(0);
    ctx.h.update(|j| {
        if j.segs.len() != nv + na {
            j.segs = vec![SegState::Wait; nv + na];
            j.tries = vec![0; nv + na];
        }
        if j.dur.is_empty() {
            j.dur = clock(media.duration());
        }
    });
    let work = work_dir(&ctx.paths, media_url);
    let _ = tokio::fs::remove_dir_all(legacy_work_dir(&ctx.paths, media_url)).await;
    claim_work(&work, media_url, audio_url).await?;
    let (vpaths, verr) = download_segments(ctx, &media, &work.join("v"), 0, &headers, &jar).await?;
    let (apaths, aerr) = match &audio {
        Some(a) => {
            let (p, e) = download_segments(ctx, a, &work.join("a"), nv, &headers, &jar).await?;
            (Some(p), e)
        }
        None => (None, None),
    };
    let failed = ctx.h.snapshot().segs.iter().filter(|s| **s == SegState::Failed).count();
    if failed > 0 {
        return Err(seg_failure(&aerr.or(verr).unwrap_or_default(), media_url).into());
    }

    // 合并
    ctx.h.update(|j| {
        j.phase = crate::model::Phase::Merge;
        j.merge = 0.0;
        j.speed = 0.0;
        j.log(tr!("下载完成，正在生成视频文件"));
    });
    let init = match &media.map {
        Some(u) => Some(fetch_init(&ctx.http, u, &headers, &jar).await?),
        None => None,
    };
    let joined_v = work.join(if media.map.is_some() { "video.mp4" } else { "video.ts" });
    concat(&vpaths, init.as_deref(), &joined_v).await?;
    let joined_a = if let (Some(a), Some(p)) = (&audio, &apaths) {
        let init = match &a.map {
            Some(u) => Some(fetch_init(&ctx.http, u, &headers, &jar).await?),
            None => None,
        };
        let jp = work.join(if a.map.is_some() { "audio.mp4" } else { "audio.ts" });
        concat(p, init.as_deref(), &jp).await?;
        Some(jp)
    } else {
        None
    };
    ctx.h.update(|j| j.merge = 30.0);

    // 没有 ffmpeg（手机上，看 Runner）：用 Rust 封装（engine/remux.rs），不转码
    if !ctx.tools.has(Tool::Ffmpeg) {
        let h = ctx.h.clone();
        super::remux::remux_async(joined_v.clone(), joined_a.clone(), out.to_path_buf(), work.join("remux"), move |p| {
            h.update(|j| j.merge = 30.0 + p * 70.0);
        })
        .await?;
        ctx.h.update(|j| j.merge = 100.0);
        let _ = tokio::fs::remove_dir_all(&work).await;
        return Ok(Output { path: out.to_path_buf(), format_done: true, reused: false });
    }
    let total = media.duration();
    let mut c = ctx.tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-progress", "pipe:1", "-i"]).arg(&joined_v);
    if let Some(a) = &joined_a {
        c.arg("-i").arg(a).args(["-map", "0:v:0", "-map", "1:a:0"]);
    }
    c.args(["-c", "copy", "-bsf:a", "aac_adtstoasc", "-movflags", "+faststart"]).arg(out);
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = crate::tools::spawn(&mut c)?;
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    while let Some(l) = lines.next_line().await? {
        if let Some(t) = crate::ffmpeg::parse_progress_time(&l) {
            let pct = if total > 0.0 { (t / total).min(1.0) } else { 0.5 };
            ctx.h.update(|j| j.merge = 30.0 + pct * 70.0);
        }
    }
    let st = child.wait().await?;
    if !st.success() {
        let mut e = String::new();
        use tokio::io::AsyncReadExt;
        if let Some(mut s) = child.stderr.take() {
            let _ = s.read_to_string(&mut e).await;
        }
        // 有的流 aac_adtstoasc 不适用，去掉再试一次
        let mut c = ctx.tools.command(Tool::Ffmpeg)?;
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(&joined_v);
        if let Some(a) = &joined_a {
            c.arg("-i").arg(a).args(["-map", "0:v:0", "-map", "1:a:0"]);
        }
        c.args(["-c", "copy", "-movflags", "+faststart"]).arg(out);
        let r = crate::tools::run_full(c, std::time::Duration::from_secs(3600)).await?;
        if !r.ok {
            return Err(errors::classify_ffmpeg(&format!("{e}\n{}", r.stderr), media_url).into());
        }
    }
    ctx.h.update(|j| j.merge = 100.0);
    let _ = tokio::fs::remove_dir_all(&work).await;
    Ok(Output { path: out.to_path_buf(), format_done: true, reused: false })
}

// ------------------------------------------------------------------ 录直播（插件嗅探到的直播列表、粘贴的直播 M3U8）

/// 直播的一路（画面，或者单独一路的声音）：接到第几段了、写到哪个文件
struct LiveTrack {
    url: String,
    /// `<目录>/video` 或 `<目录>/audio`，第一次读到列表时按有没有初始化分段补上扩展名（.mp4 / .ts）
    stem: PathBuf,
    file: Option<PathBuf>,
    /// 下一段的序号（`#EXT-X-MEDIA-SEQUENCE` 起算）；还没开始时是 None
    next: Option<u64>,
    bytes: u64,
    /// 列表出现了 `#EXT-X-ENDLIST`：直播结束了
    ended: bool,
    /// 每段最长几秒
    target: f64,
    /// 连着几段没下到（网络断了、地址过期了）
    misses: u32,
}

impl LiveTrack {
    fn new(url: &str, stem: PathBuf) -> LiveTrack {
        LiveTrack { url: url.to_string(), stem, file: None, next: None, bytes: 0, ended: false, target: 6.0, misses: 0 }
    }

    /// 读一次列表，把新出现的分段按顺序接在文件后面。返回这次接上了几段。
    /// 点了「停止并保存」（`ctx.finish`）：正在下的那一段不要了，已经接上的都是完整的分段（不会在写到一半时被打断）
    async fn poll(&mut self, ctx: &Ctx, headers: &BTreeMap<String, String>, jar: &Jar, sh: &Shared) -> Result<usize> {
        let text = tokio::select! {
            r = fetch_text(&ctx.http, &self.url, headers, jar) => r?,
            _ = ctx.finish.cancelled() => return Ok(0),
        };
        let m = parse_media(&text, &Url::parse(&self.url)?)?;
        self.target = m.target.or_else(|| m.segments.last().map(|s| s.dur)).filter(|t| *t > 0.0).unwrap_or(6.0);
        self.ended = m.endlist;
        let (Some(first), Some(last)) = (m.segments.first().map(|s| s.seq), m.segments.last().map(|s| s.seq)) else { return Ok(0) };
        let file = match &self.file {
            Some(f) => f.clone(),
            None => {
                let f = self.stem.with_extension(if m.map.is_some() { "mp4" } else { "ts" });
                let mut out = tokio::fs::File::create(&f).await?;
                // fMP4：先写一次初始化分段，后面的分段直接接上就是一个能播放的分段式 MP4
                if let Some(init) = &m.map {
                    out.write_all(&fetch_init(&ctx.http, init, headers, jar).await?).await?;
                    out.flush().await?;
                }
                self.file = Some(f.clone());
                f
            }
        };
        let (start, lost) = playlist::resume(self.next, first, last);
        if lost > 0 {
            ctx.h.update(|j| j.warn(tr!("网络慢了一点，直播往前走了，中间有 {n} 段没来得及录", n = lost)));
        }
        let mut n = 0;
        let mut f = tokio::fs::OpenOptions::new().append(true).open(&file).await?;
        for seg in m.segments.iter().filter(|s| s.seq >= start) {
            // 先下到旁边，下完整了才接上去
            let tmp = self.stem.with_extension("seg");
            let got = tokio::select! {
                r = fetch_retry(&ctx.http, seg, headers, jar, sh, &tmp) => r,
                _ = ctx.finish.cancelled() => break,
            };
            match got {
                Ok(_) => {
                    self.bytes += append(&mut f, &tmp).await?;
                    let _ = tokio::fs::remove_file(&tmp).await;
                    self.misses = 0;
                    n += 1;
                }
                Err(e) => {
                    self.misses += 1;
                    let why = e.to_string();
                    ctx.h.update(|j| j.warn(tr!("直播的一段一直没下到，跳过（{reason}）", reason = why)));
                    if self.misses >= 10 {
                        return Err(seg_failure(&format!("{} → {why}", seg.uri), &self.url).into());
                    }
                }
            }
            self.next = Some(seg.seq.saturating_add(1));
        }
        f.flush().await?;
        Ok(n)
    }
}

/// 录直播：每隔一会儿重新读分段列表，新出现的分段按顺序接在后面，直到点了「停止并保存」（`ctx.finish`）或者直播结束（列表出现 ENDLIST）。
/// 接起来的原始数据在 `<数据目录>/work/hls-rec-…/`（Captae 中途退出时，下次打开从这里整理），最后原样封装成 `out` 旁边一个能播放的文件
/// （扩展名按内容定，见 `ffmpeg::tidy_recording`）。网络断了、地址过期了：录到了东西就照样保存，什么都没录到才算失败
pub async fn record(ctx: &Ctx, media_url: &str, audio_url: Option<&str>, out: &Path) -> Result<Output> {
    let req = ctx.h.snapshot().req;
    let headers = req.headers.clone();
    let jar = ctx.auth.jar();
    let work = ctx.paths.work.join(format!("hls-rec-{}-{}", crate::util::url_key(media_url), crate::util::stamp()));
    tokio::fs::create_dir_all(&work).await?;
    ctx.note_raw(&work);
    let sh = Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) };
    let mut v = LiveTrack::new(media_url, work.join("video"));
    let mut a = audio_url.map(|u| LiveTrack::new(u, work.join("audio")));
    let mut meter = SpeedMeter::default();
    let mut fails = 0u32;
    let mut broke: Option<anyhow::Error> = None;
    let mut stopped = false;
    loop {
        let step = async {
            let mut n = v.poll(ctx, &headers, &jar, &sh).await?;
            if let Some(a) = a.as_mut() {
                n += a.poll(ctx, &headers, &jar, &sh).await?;
            }
            anyhow::Ok(n)
        };
        // 不在这里打断：poll 自己在两段之间看「停止」，写进文件的都是完整的分段
        let got = step.await;
        if ctx.finish.is_cancelled() {
            stopped = true;
            break;
        }
        let n = match got {
            Ok(n) => {
                fails = 0;
                n
            }
            Err(e) => {
                // 列表一时读不到（网络抖动）：过一会儿再读，连着 5 次读不到才算断了
                fails += 1;
                if fails >= 5 {
                    broke = Some(e);
                    break;
                }
                0
            }
        };
        let total = v.bytes + a.as_ref().map(|a| a.bytes).unwrap_or(0);
        let sp = meter.push(total as f64);
        ctx.h.update(|j| {
            j.got = mb(total as f64);
            j.speed = mb(sp);
        });
        if v.ended && a.as_ref().is_none_or(|a| a.ended) {
            ctx.h.update(|j| j.log(tr!("直播结束了")));
            break;
        }
        let wait = playlist::wait_secs(v.target, n > 0);
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs_f64(wait)) => {}
            _ = ctx.finish.cancelled() => { stopped = true; break; }
        }
    }
    let total = v.bytes + a.as_ref().map(|a| a.bytes).unwrap_or(0);
    if total == 0 {
        let _ = tokio::fs::remove_dir_all(&work).await;
        return Err(broke.unwrap_or_else(|| anyhow!(tr!("还没有录到内容"))));
    }
    if let Some(e) = &broke {
        let f = errors::from_anyhow(e, media_url);
        ctx.h.update(|j| j.warn(tr!("录制中断了（{reason}），录到的部分照样保存", reason = f.message)));
    }
    // 点了停止的话 act(Stop) 已经记过；直播自己结束、网络断了的这里记上（会重复记，没关系）
    ctx.note_stopping();
    if !stopped && broke.is_none() {
        tracing::debug!("直播的列表出现了结尾，录制结束");
    }
    ctx.h.update(|j| j.log(tr!("正在把录到的部分整理成能播放的文件")));
    let dir = out.parent().unwrap_or(Path::new("."));
    let stem = out.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let vfile = v.file.clone().ok_or_else(|| anyhow!(tr!("还没有录到内容")))?;
    let afile = a.as_ref().and_then(|a| a.file.clone()).filter(|_| a.as_ref().is_some_and(|a| a.bytes > 0));
    let path = crate::ffmpeg::tidy_recording(&ctx.tools, &vfile, afile.as_deref(), dir, &stem).await?;
    let _ = tokio::fs::remove_dir_all(&work).await;
    Ok(Output { path, format_done: true, reused: false })
}

/// 录直播的中间目录里录到的部分（Captae 在录制中途退出、下次打开时整理用）：画面那一路和单独一路的声音
pub fn recorded_tracks(dir: &Path) -> (Option<PathBuf>, Option<PathBuf>) {
    let pick = |stem: &str| ["mp4", "ts"].iter().map(|e| dir.join(format!("{stem}.{e}"))).find(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0));
    (pick("video"), pick("audio"))
}

// ------------------------------------------------------------------ 只下一小段（命令行 --sample）

async fn fetch_retry(http: &reqwest::Client, seg: &Segment, headers: &BTreeMap<String, String>, jar: &Jar, sh: &Shared, to: &Path) -> Result<u64> {
    let mut tries = 0u8;
    loop {
        match fetch_segment(http, seg, headers, jar, sh, to).await {
            Ok(n) => return Ok(n),
            Err(e) => {
                tries += 1;
                if tries >= MAX_TRIES {
                    return Err(e);
                }
                tokio::time::sleep(std::time::Duration::from_millis(800 * tries as u64)).await;
            }
        }
    }
}

async fn fetch_init(http: &reqwest::Client, init: &Init, headers: &BTreeMap<String, String>, jar: &Jar) -> Result<Vec<u8>> {
    let url = init.uri.as_str();
    let mut r = http.get(url);
    for (k, v) in headers {
        r = r.header(k, v);
    }
    r = jar.apply(r, url, headers);
    if let Some((len, off)) = init.range {
        r = r.header("Range", format!("bytes={}-{}", off, off + len.saturating_sub(1)));
    }
    let resp = r.send().await.map_err(|e| errors::from_reqwest(&e, url))?;
    if !resp.status().is_success() {
        return Err(errors::http_status(resp.status().as_u16(), url).into());
    }
    // 说了范围的：服务器不认 Range、回了整个文件（200）时只读到这一段的末尾为止，不把整个文件读进内存
    let mut b = match init.range {
        Some((len, off)) => read_up_to(resp, (off.saturating_add(len) as usize).min(MAX_INIT), url).await?,
        None => read_limited(resp, MAX_INIT, url).await?,
    };
    // 服务器不认 Range、回了整个文件（200）：只留要的那一段
    if let Some((len, off)) = init.range {
        if b.len() as u64 > len {
            let start = (off as usize).min(b.len());
            let end = (start + len as usize).min(b.len());
            b = b[start..end].to_vec();
        }
    }
    Ok(b)
}

/// 下前面的分片，攒够 `max_bytes`（或下完时长 `max_secs`）就停；返回下了多少秒。
async fn sample_track(http: &reqwest::Client, url: &str, headers: &BTreeMap<String, String>, jar: &Jar, max_bytes: u64, max_secs: Option<f64>, out: &Path) -> Result<f64> {
    let media = parse_media(&fetch_text(http, url, headers, jar).await?, &Url::parse(url)?)?;
    if media.segments.is_empty() {
        return Err(Failure::new(ErrorCode::NoMedia, tr!("分片列表是空的"), format!("no segments: {url}")).into());
    }
    let sh = Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) };
    let mut f = tokio::fs::File::create(out).await?;
    if let Some(m) = &media.map {
        f.write_all(&fetch_init(http, m, headers, jar).await?).await?;
    }
    let (mut got, mut secs) = (0u64, 0.0);
    let tmp = out.with_extension("seg");
    for seg in &media.segments {
        fetch_retry(http, seg, headers, jar, &sh, &tmp).await.map_err(|e| seg_failure(&format!("{} → {e:#}", seg.uri), url))?;
        got += append(&mut f, &tmp).await?;
        secs += seg.dur;
        let enough = match max_secs {
            Some(t) => secs >= t,
            None => got >= max_bytes,
        };
        if enough {
            break;
        }
    }
    f.flush().await?;
    let _ = tokio::fs::remove_file(&tmp).await;
    Ok(secs)
}

/// 只下开头一小段，封装成 MP4（命令行 `captae download --sample`，批量测试用）。
/// 视频按大小截（够 `max_bytes` 就停），单独的声音列表按视频的时长截。
pub async fn sample(http: &reqwest::Client, tools: &crate::tools::Toolbox, media_url: &str, audio_url: Option<&str>, headers: &BTreeMap<String, String>, max_bytes: u64, work: &Path, out: &Path) -> Result<()> {
    tokio::fs::create_dir_all(work).await?;
    // 命令行的样片：没有登录状态
    let jar = &Jar::default();
    let probe_media = parse_media(&fetch_text(http, media_url, headers, jar).await?, &Url::parse(media_url)?)?;
    let ext = if probe_media.map.is_some() { "mp4" } else { "ts" };
    let v = work.join(format!("video.{ext}"));
    let secs = sample_track(http, media_url, headers, jar, max_bytes, None, &v).await?;
    let a = match audio_url {
        Some(u) => {
            let p = work.join("audio.part");
            sample_track(http, u, headers, jar, u64::MAX, Some(secs), &p).await?;
            Some(p)
        }
        None => None,
    };
    let run = |bsf: bool| {
        let mut c = tools.command(Tool::Ffmpeg)?;
        c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(&v);
        if let Some(a) = &a {
            c.arg("-i").arg(a).args(["-map", "0:v:0", "-map", "1:a:0"]);
        }
        c.args(["-c", "copy"]);
        if bsf {
            c.args(["-bsf:a", "aac_adtstoasc"]);
        }
        c.args(["-movflags", "+faststart"]).arg(out);
        anyhow::Ok(c)
    };
    let r = crate::tools::run_full(run(true)?, std::time::Duration::from_secs(600)).await?;
    if !r.ok {
        let r2 = crate::tools::run_full(run(false)?, std::time::Duration::from_secs(600)).await?;
        if !r2.ok {
            return Err(errors::classify_ffmpeg(&format!("{}\n{}", r.stderr, r2.stderr), media_url).into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_sizes_follow_bitrate() {
        // iOS 实测的主列表：10 秒，两档 0.94 / 0.43 Mbps。原来都估成 1 MB
        let t = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=998656,AVERAGE-BANDWIDTH=939248,RESOLUTION=640x360\n0.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=469248,AVERAGE-BANDWIDTH=434656,RESOLUTION=320x180\n1.m3u8\n";
        let v = parse_master(t, &Url::parse("http://h/m.m3u8").unwrap());
        let (a, b) = (size_mb(v[0].bps, 10.0), size_mb(v[1].bps, 10.0));
        assert_eq!((a, b), (1.17, 0.54));
        assert!(a > b);
        // 给人看的码率照旧一位小数
        assert_eq!((v[0].b, v[1].b), (0.9, 0.4));
    }

    #[test]
    fn segment_failures() {
        let f = seg_failure("https://cdn.a.com/s1.ts → HTTP 403", "https://cdn.a.com/index.m3u8");
        assert_eq!(f.code, ErrorCode::NeedVerify);
        assert!(f.raw.contains("s1.ts"));
        assert_eq!(seg_failure("https://cdn.a.com/s1.ts → HTTP 404", "https://cdn.a.com/index.m3u8").code, ErrorCode::Unavailable);
        let f = seg_failure("https://cdn.a.com/s1.ts → 30 秒没有收到数据", "https://cdn.a.com/index.m3u8");
        assert_eq!((f.code, f.message.as_str()), (ErrorCode::Network, "有一小部分一直没下载成功，可以再试一次"));
        assert_eq!(seg_failure("不支持的加密方式 SAMPLE-AES（可能是 DRM 保护的视频）", "https://a/x.m3u8").code, ErrorCode::Drm);
        let base = Url::parse("https://a.com/x.m3u8").unwrap();
        let e = parse_media("<html>login</html>", &base).unwrap_err();
        assert_eq!(errors::failure_in(&e).unwrap().code, ErrorCode::NoMedia);
    }

    const MASTER: &str = "#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"aud\",NAME=\"en\",DEFAULT=YES,URI=\"audio/en.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=4500000,RESOLUTION=1920x1080,AUDIO=\"aud\"
1080/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
360/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720,CODECS=\"avc1.4d401f,mp4a.40.2\"
http://cdn.example.com/720/index.m3u8
";
    #[test]
    fn master() {
        let base = Url::parse("https://a.com/x/master.m3u8").unwrap();
        let v = parse_master(MASTER, &base);
        assert_eq!(v.iter().map(|v| v.p.as_str()).collect::<Vec<_>>(), ["1080p", "720p", "360p"]);
        assert_eq!(v[0].uri, "https://a.com/x/1080/index.m3u8");
        assert_eq!(v[0].audio.as_deref(), Some("https://a.com/x/audio/en.m3u8"));
        assert_eq!(v[0].r, "1920×1080");
        assert_eq!(v[1].uri, "http://cdn.example.com/720/index.m3u8");
        assert_eq!(v[0].b, 4.5);
    }
    #[test]
    fn media() {
        let t = "#EXTM3U
#EXT-X-TARGETDURATION:10
#EXT-X-MEDIA-SEQUENCE:7
#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\",IV=0x0000000000000000000000000000000A
#EXTINF:9.009,
seg7.ts
#EXTINF:3.5,
seg8.ts
#EXT-X-KEY:METHOD=NONE
#EXTINF:1,
seg9.ts
#EXT-X-ENDLIST
";
        let m = parse_media(t, &Url::parse("https://a.com/p/index.m3u8").unwrap()).unwrap();
        assert_eq!(m.segments.len(), 3);
        assert!(m.endlist);
        assert_eq!(m.segments[0].seq, 7);
        assert_eq!(m.segments[1].uri, "https://a.com/p/seg8.ts");
        let k = m.segments[0].key.as_ref().unwrap();
        assert_eq!(k.uri.as_deref(), Some("https://a.com/p/key.bin"));
        assert_eq!(k.iv.unwrap()[15], 10);
        assert!(m.segments[2].key.is_none());
        assert!((m.duration() - 13.509).abs() < 1e-9);
    }
    #[test]
    fn aes_roundtrip() {
        use aes::cipher::BlockEncryptMut;
        type Enc = cbc::Encryptor<aes::Aes128>;
        let key = [7u8; 16];
        let iv = seq_iv(3);
        let plain = b"hello captae segment data".to_vec();
        let mut buf = plain.clone();
        buf.resize(32, 0);
        let ct = Enc::new(&key.into(), &iv.into()).encrypt_padded_mut::<Pkcs7>(&mut buf, plain.len()).unwrap().to_vec();
        let decrypt = |ct: &[u8], step: usize| {
            let mut d = Decryptor::new(&key, &iv);
            let mut out = vec![];
            for c in ct.chunks(step) {
                out.extend(d.push(c));
            }
            d.finish().map(|p| [out, p].concat())
        };
        assert_eq!(decrypt(&ct, 1000).unwrap(), plain);
        // 一块一块地来，切在哪都一样；正好是整数个分组的也一样（最后多一个全是填充的分组）
        for len in [0usize, 1, 15, 16, 17, 4096, 100_003] {
            let plain: Vec<u8> = (0..len).map(|i| (i * 7) as u8).collect();
            let mut buf = plain.clone();
            buf.resize(len + 16, 0);
            let ct = Enc::new(&key.into(), &iv.into()).encrypt_padded_mut::<Pkcs7>(&mut buf, len).unwrap().to_vec();
            for step in [1usize, 15, 16, 33, 8192] {
                assert!(decrypt(&ct, step).unwrap() == plain, "{len} 字节，每次 {step}");
            }
            // 少了一截的解不出来
            assert!(decrypt(&ct[..ct.len() - 1], 16).is_err());
        }
        assert!(decrypt(&[], 16).is_err());
    }

    /// 安全扫描 F4：分段边下边写盘，不等整段到齐（到齐才写就是整段在内存里）；断在半路的，写了一半的删掉、进度退回去
    #[tokio::test]
    async fn segments_stream_to_disk() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let (go, wait) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut b = [0u8; 4096];
            let _ = s.read(&mut b).await;
            s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", 8 << 20).as_bytes()).await.unwrap();
            s.write_all(&vec![1u8; 4 << 20]).await.unwrap();
            // 前一半到盘上了，断开：这一段没下完整
            let _ = wait.await;
        });
        let d = tempfile::tempdir().unwrap();
        let to = d.path().join("00000.part");
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let sh = Arc::new(Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) });
        let seg = Segment { uri: format!("http://{addr}/s.ts"), dur: 1.0, seq: 0, key: None, range: None };
        let (sh2, to2) = (sh.clone(), to.clone());
        let t = tokio::spawn(async move { fetch_segment(&http, &seg, &BTreeMap::new(), &Jar::default(), &sh2, &to2).await });
        let mut on_disk = 0;
        for _ in 0..200 {
            on_disk = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
            if on_disk >= 3 << 20 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(on_disk >= 3 << 20, "一半到了还没写盘：{on_disk}");
        let _ = go.send(());
        assert!(t.await.unwrap().is_err());
        assert!(!to.exists(), "没下完整的删掉");
        assert_eq!(*sh.bytes.lock().await, 0.0);
    }
    /// apple-da3434（bipbop_adv_example_hevc 的 v2/prog_index.m3u8 开头，2026-11-24 抓的）：整个视频是一个 main.mp4，
    /// 初始化分片和每一段都是字节范围
    #[test]
    fn byterange_init() {
        let t = "#EXTM3U
#EXT-X-TARGETDURATION:8
#EXT-X-VERSION:7
#EXT-X-MEDIA-SEQUENCE:1
#EXT-X-PLAYLIST-TYPE:VOD
#EXT-X-INDEPENDENT-SEGMENTS
#EXT-X-MAP:URI=\"main.mp4\",BYTERANGE=\"1118@0\"
#EXTINF:7.13333,\t
#EXT-X-BYTERANGE:283270@1118
main.mp4
#EXTINF:8.00000,\t
#EXT-X-BYTERANGE:315608@284388
main.mp4
#EXTINF:8.00000,\t
#EXT-X-BYTERANGE:312406
main.mp4
#EXT-X-ENDLIST
";
        let m = parse_media(t, &Url::parse("https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_adv_example_hevc/v2/prog_index.m3u8").unwrap()).unwrap();
        let init = m.map.clone().unwrap();
        assert_eq!(init.uri, "https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_adv_example_hevc/v2/main.mp4");
        assert_eq!(init.range, Some((1118, 0)), "初始化分片只是开头 1118 字节，不是整个文件");
        assert_eq!(m.segments[0].range, Some((1118, 284388)));
        // 不写偏移：接着同一个文件上一段的末尾（284388 + 315608）
        assert_eq!(m.segments[2].range, Some((599996, 912402)));
        assert!((m.duration() - 23.13333).abs() < 1e-6);
        // 没有 BYTERANGE 的 MAP 照旧
        let m = parse_media("#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\ns1.m4s\n#EXT-X-ENDLIST\n", &Url::parse("https://a.com/x/i.m3u8").unwrap()).unwrap();
        assert_eq!(m.map, Some(Init { uri: "https://a.com/x/init.mp4".into(), range: None }));
    }

    /// googleapis-30c1e9（Shaka 的 angel-one-widevine-hls，2026-11-24 抓的）：前两段不加密，后面是 Widevine
    #[test]
    fn widevine_is_drm() {
        let t = "#EXTM3U
#EXT-X-VERSION:6
#EXT-X-TARGETDURATION:5
#EXT-X-PLAYLIST-TYPE:VOD
#EXT-X-MAP:URI=\"v-0576p-1400k-libx264-init.mp4\"
#EXTINF:4.000,
v-0576p-1400k-libx264-s1.mp4
#EXTINF:4.000,
v-0576p-1400k-libx264-s2.mp4
#EXT-X-DISCONTINUITY
#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAAAPnBzc2gAAAAA7e+LqXnWSs6jyCfc1R0h7QAAAB4iFnNoYWthX2NlYzJmNjRhYTc4OTBhMTFI49yVmwY=\",KEYID=0x800AACAA522958AE888062B5695DB6BF,KEYFORMATVERSIONS=\"1\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"
#EXTINF:4.000,
v-0576p-1400k-libx264-s3.mp4
#EXT-X-ENDLIST
";
        let m = parse_media(t, &Url::parse("https://storage.googleapis.com/shaka-demo-assets/angel-one-widevine-hls/playlist_v-0576p-1400k-libx264.mp4.m3u8").unwrap()).unwrap();
        assert!(drm_in(None, &m).is_some_and(|w| w.contains("SAMPLE-AES-CTR")));
        // AES-128 自己能解，不算 DRM
        let aes = parse_media("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\"\n#EXTINF:4,\ns1.ts\n#EXT-X-ENDLIST\n", &Url::parse("https://a.com/x.m3u8").unwrap()).unwrap();
        assert!(drm_in(None, &aes).is_none());
        // 主列表里的 SESSION-KEY（FairPlay）
        let master = "#EXTM3U\n#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nv.m3u8\n";
        assert!(drm_in(Some(master), &Media::default()).is_some());
        assert!(drm_key("SAMPLE-AES", Some("identity")) && !drm_key("AES-128", Some("identity")) && !drm_key("NONE", None));
        assert_eq!(drm_failure("https://a/x.m3u8", "x".into()).code, ErrorCode::Drm);
    }

    /// issue #20：央视网私有加密的高清（/asp/h5e/、/asp/enc/、/asp/enc2/）认得出，不加密的 /asp/hls/ 和别的网站照旧。
    /// 例子和插件的 scripts/test-extension.mjs 里 scrambledHls 那一组一样，改一边要改另一边
    #[tokio::test]
    async fn scrambled_cctv_hls() {
        let p = "0303000a/3/default/d936e7f7b1de4d34af7666026dc2f5d4";
        for u in [
            format!("https://dh5.cntv.cdn20.com/asp/h5e/hls/main/{p}/main.m3u8?maxbr=2048&contentid=15120519184043"),
            format!("https://dh5.cntv.cdn20.com/asp/h5e/hls/1200/{p}/1200.m3u8"),
            format!("https://dhls.cntv.cdn20.com/asp/enc/hls/main/{p}/main.m3u8?maxbr=2048&contentid=18120319242338"),
            format!("https://dhls2.cntv.cdn20.com/asp/enc2/hls/2000/{p}/2000.m3u8"),
            format!("https://dh5.cntv.myalicdn.com/asp/h5e/hls/450/{p}/450.m3u8"),
        ] {
            assert_eq!(scrambled(&u), Some("cctv"), "{u}");
        }
        for u in [
            format!("https://hls.cntv.cdn20.com/asp/hls/main/{p}/main.m3u8?maxbr=2048"),
            format!("https://hls.cntv.cdn20.com/asp/hls/450/{p}/450.m3u8"),
            format!("https://dhls.cntv.cdn20.com/asp/hlsaudio/hls/main/{p}/main.m3u8"),
            "https://example.com/asp/h5e/hls/main/x/main.m3u8".into(),
            "https://notcntv.com/asp/enc/hls/main.m3u8".into(),
            "not a url".into(),
        ] {
            assert_eq!(scrambled(&u), None, "{u}");
        }
        // 读取时直接拦下（不联网：认出来就不去读列表）
        let e = probe(&reqwest::Client::new(), &format!("https://dh5.cntv.cdn20.com/asp/h5e/hls/main/{p}/main.m3u8"), &BTreeMap::new(), &Jar::default()).await.err().unwrap();
        assert_eq!(crate::errors::failure_in(&e).unwrap().code, ErrorCode::Drm);
    }

    /// 竖屏的清晰度按短边叫（插件发现：B 站竖屏列成「1920p、854p、640p」）
    #[test]
    fn vertical_labels() {
        let t = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=4000000,RESOLUTION=1080x1920\nhi.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=1000000,RESOLUTION=480x854\nmid.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=500000,RESOLUTION=360x640\nlo.m3u8\n";
        let v = parse_master(t, &Url::parse("https://a.com/m.m3u8").unwrap());
        assert_eq!(v.iter().map(|v| v.p.as_str()).collect::<Vec<_>>(), ["1080p", "480p", "360p"]);
        assert_eq!(v[0].r, "1080×1920");
    }

    /// 720p 的码率比 1080p 还高（两档编码不一样，网站上真有）：第一个是清晰度最高的，选 1080p 拿到的是 1080p。
    /// 原来按码率排，最高那档、选 1080p 都下成 720p。没写分辨率的（多半是只有声音的那一路）排在最后
    #[test]
    fn sharpest_first() {
        let t = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9000000\nx.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=6000000,RESOLUTION=1280x720\n7.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080\n10.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=5040000,RESOLUTION=1920x1080\n10b.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=nan,RESOLUTION=640x360\n3.m3u8\n";
        let v = parse_master(t, &Url::parse("https://a.com/m.m3u8").unwrap());
        assert_eq!(v.iter().map(|v| v.p.as_str()).collect::<Vec<_>>(), ["1080p", "720p", "360p", "9000 kbps"]);
        assert!(v[0].uri.ends_with("10b.m3u8"), "同一档留码率高的，差得再少也算");
        assert_eq!(v[2].bps, 0.0);
    }

    /// 列表里的数大得离谱、写得不对：整份不要，不会算着算着溢出（原来调试版直接崩，正式版绕回到文件开头）
    #[test]
    fn absurd_numbers() {
        let base = Url::parse("https://a.com/p/i.m3u8").unwrap();
        let max = u64::MAX;
        let bad = |t: String| parse_media(&format!("#EXTM3U\n{t}"), &base).is_err();
        assert!(bad(format!("#EXT-X-BYTERANGE:10@{max}\n#EXTINF:1,\na.mp4\n")));
        assert!(bad(format!("#EXT-X-BYTERANGE:{max}@0\n#EXTINF:1,\na.mp4\n#EXT-X-BYTERANGE:10\n#EXTINF:1,\na.mp4\n")));
        assert!(bad("#EXT-X-BYTERANGE:x@0\n#EXTINF:1,\na.mp4\n".into()));
        assert!(bad(format!("#EXT-X-MAP:URI=\"i.mp4\",BYTERANGE=\"10@{max}\"\n#EXTINF:1,\na.mp4\n")));
        assert!(bad(format!("#EXT-X-MEDIA-SEQUENCE:{max}\n#EXTINF:1,\na.ts\n#EXTINF:1,\nb.ts\n")));
        for d in ["nan", "inf", "-1", "1e300"] {
            let m = parse_media(&format!("#EXTM3U\n#EXT-X-TARGETDURATION:{d}\n#EXTINF:{d},\na.ts\n#EXTINF:2,\nb.ts\n"), &base).unwrap();
            assert_eq!((m.duration(), m.target), (2.0, None), "{d}");
        }
    }

    /// 服务器不认 Range、每次都回整个文件（200）：只留这一段要的那几个字节。原来每一段都存成整个文件，接起来是好多份
    #[tokio::test]
    async fn range_is_kept_when_server_ignores_it() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let sh = Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) };
        let d = tempfile::tempdir().unwrap();
        let to = d.path().join("s.part");
        let (whole, l) = (body.clone(), tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap());
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, axum::Router::new().fallback(move || async move { whole })).await });
        for (start, end) in [(50u64, 150u64), (70_001, 270_001), (299_999, 300_000), (0, 300_000), (300_000, 300_010)] {
            let seg = Segment { uri: format!("http://{addr}/main.mp4"), dur: 1.0, seq: 0, key: None, range: Some((start, end)) };
            let r = fetch_segment(&http, &seg, &BTreeMap::new(), &Jar::default(), &sh, &to).await;
            if start >= body.len() as u64 {
                assert!(r.is_err() && !to.exists(), "文件没那么长");
                continue;
            }
            assert_eq!(r.unwrap(), end - start);
            assert!(std::fs::read(&to).unwrap() == body[start as usize..end as usize]);
        }
    }

    #[test]
    fn attr_parsing() {
        let a = attrs("BANDWIDTH=1,CODECS=\"a,b\",RESOLUTION=1x2");
        assert_eq!(a["CODECS"], "a,b");
        assert_eq!(a["RESOLUTION"], "1x2");
    }
    fn too_big(r: Result<Media>) -> bool {
        r.err().and_then(|e| errors::failure_in(&e).map(|f| f.reason.as_deref() == Some("playlist_too_big"))).unwrap_or(false)
    }

    /// F6：列表里的地址长度、分段数、地址加起来的总量都有上限（原来每段各存一份密钥和地址，一份 4 MB 的列表能要走几百 GB 内存）
    #[test]
    fn playlist_limits() {
        let base = Url::parse("https://a.com/p/i.m3u8").unwrap();
        let long = "a".repeat(8193);
        assert!(too_big(parse_media(&format!("#EXTM3U\n#EXTINF:1,\n{long}\n#EXT-X-ENDLIST\n"), &base)), "分段地址太长");
        assert!(too_big(parse_media(&format!("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"{long}\"\n#EXTINF:1,\ns.ts\n#EXT-X-ENDLIST\n"), &base)), "密钥地址太长");
        assert!(too_big(parse_media(&format!("#EXTM3U\n#EXT-X-MAP:URI=\"{long}\"\n#EXTINF:1,\ns.ts\n#EXT-X-ENDLIST\n"), &base)), "初始化分片地址太长");
        // 列表自己的地址很长：每段拼出来的地址跟着长
        let long_base = Url::parse(&format!("https://a.com/{}/i.m3u8", "d".repeat(8200))).unwrap();
        assert!(too_big(parse_media("#EXTM3U\n#EXTINF:1,\nsegment-0001.ts\n#EXT-X-ENDLIST\n", &long_base)));
        let many = format!("#EXTM3U\n{}#EXT-X-ENDLIST\n", "#EXTINF:1,\ns.ts\n".repeat(100_001));
        assert!(too_big(parse_media(&many, &base)), "分段太多");
        // 没到上限的照常
        let ok = format!("#EXTM3U\n{}#EXT-X-ENDLIST\n", "#EXTINF:1,\ns.ts\n".repeat(20_000));
        assert_eq!(parse_media(&ok, &base).unwrap().segments.len(), 20_000);
        let signed = format!("s.ts?token={}", "t".repeat(4000));
        assert_eq!(parse_media(&format!("#EXTM3U\n#EXTINF:1,\n{signed}\n#EXT-X-ENDLIST\n"), &base).unwrap().segments.len(), 1);
        // 主列表：太长的那一路不要，路数有上限
        let master = format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=1280x720\n{long}\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\nok.m3u8\n");
        let v = parse_master(&master, &base);
        assert_eq!(v.iter().map(|v| v.p.as_str()).collect::<Vec<_>>(), ["360p"]);
        let lots: String = (0..5000).map(|i| format!("#EXT-X-STREAM-INF:BANDWIDTH={},RESOLUTION=99999x{}\nv{i}.m3u8\n", i + 1, i + 144)).collect();
        assert!(parse_master(&format!("#EXTM3U\n{lots}"), &base).len() <= 1000);
    }

    /// F6：正文也有上限（列表、密钥、初始化分片、分段），不会被一个发不完的回应撑爆
    #[tokio::test]
    async fn oversized_bodies_are_cut_off() {
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let jar = Jar::default();
        let none = BTreeMap::new();
        let mut big = b"#EXTM3U\n".to_vec();
        big.resize(MAX_PLAYLIST + 1024, b'#');
        let (addr, _) = crate::net::testkit::local_site(big).await;
        let e = fetch_text(&http, &format!("http://{addr}/big.m3u8"), &none, &jar).await.unwrap_err();
        assert_eq!(errors::failure_in(&e).and_then(|f| f.reason.clone()).as_deref(), Some("playlist_too_big"), "{e:#}");
        // 密钥最多 4 KB（真的密钥 16 字节）；初始化分片说了范围的只读到范围为止
        let (addr, _) = crate::net::testkit::local_site(vec![7u8; 1 << 20]).await;
        let seg = Segment { uri: format!("http://{addr}/s.ts"), dur: 1.0, seq: 0, key: Some(Arc::new(Key { method: "AES-128".into(), uri: Some(format!("http://{addr}/k.key")), iv: None, keyformat: None })), range: None };
        let sh = Shared { keys: Mutex::new(HashMap::new()), bytes: Mutex::new(0.0), last_err: Mutex::new(None) };
        let d = tempfile::tempdir().unwrap();
        assert!(fetch_segment(&http, &seg, &none, &jar, &sh, &d.path().join("s.part")).await.is_err());
        assert!(sh.keys.lock().await.is_empty());
        let init = fetch_init(&http, &Init { uri: format!("http://{addr}/main.mp4"), range: Some((100, 50)) }, &none, &jar).await.unwrap();
        assert_eq!(init.len(), 100);
        assert_eq!(read_limited(http.get(format!("http://{addr}/x")).send().await.unwrap(), 4096, "x").await.map(|b| b.len()).map_err(|e| e.to_string()).ok(), None);
    }

    /// F6：同一把密钥各段共用一份，不各存一份
    #[test]
    fn key_is_shared_between_segments() {
        let m = parse_media("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.bin\"\n#EXTINF:1,\na.ts\n#EXTINF:1,\nb.ts\n#EXT-X-ENDLIST\n", &Url::parse("https://a.com/i.m3u8").unwrap()).unwrap();
        assert!(Arc::ptr_eq(m.segments[0].key.as_ref().unwrap(), m.segments[1].key.as_ref().unwrap()));
    }

    /// F13、F14：分片目录记着是哪条链接的；不是自己的（名字撞了、旧版本留下的）清空了再用
    #[tokio::test]
    async fn work_dir_belongs_to_one_playlist() {
        let d = tempfile::tempdir().unwrap();
        let work = d.path().join("hls-x");
        claim_work(&work, "https://a.com/v.m3u8", None).await.unwrap();
        std::fs::create_dir_all(work.join("v")).unwrap();
        std::fs::write(work.join("v/00000.seg"), b"mine").unwrap();
        // 同一条链接再来（暂停后继续）：下好的留着
        claim_work(&work, "https://a.com/v.m3u8", None).await.unwrap();
        assert!(work.join("v/00000.seg").exists());
        // 别的链接、换了声音那一路：不认里面的分片
        claim_work(&work, "https://evil.example/v.m3u8", None).await.unwrap();
        assert!(!work.join("v/00000.seg").exists());
        std::fs::create_dir_all(work.join("v")).unwrap();
        std::fs::write(work.join("v/00000.seg"), b"x").unwrap();
        claim_work(&work, "https://evil.example/v.m3u8", Some("https://evil.example/a.m3u8")).await.unwrap();
        assert!(!work.join("v/00000.seg").exists());
        // 名字用 SHA-256（128 位），不是 FNV
        let k = crate::util::url_digest("https://a.com/v.m3u8");
        assert_eq!((k.len(), k.as_str()), (32, &hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"https://a.com/v.m3u8"))[..32]));
    }
}
