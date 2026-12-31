//! 哔哩哔哩：视频本身交给 yt-dlp 读，这里管分 P 的几样（FIXES 第 18 项）。
//!
//! - 链接里没写 `?p=` 的视频页：让 yt-dlp 把各 P 当列表列出来，等用户选（[`parts`]）；各 P 的名字、时长、封面从分 P 接口补上（[`name_parts`]）
//! - 写了 `?p=` 的：只读那一 P，再查一次一共几 P，界面上写「第 2 P，共 5 P」（[`set`]）
//!
//! - 合集、收藏夹、UP 主的视频、番剧的一季：yt-dlp 只给编号，标题、时长、封面从它请求到的网页和接口回复里补（[`fill`]）
//! - 单个视频在合集里、一集番剧在一季里：记下来，界面上能去下整个（[`fill`]、[`bangumi_season`]）
//!
//! 完整下载时按字节范围请求（`--http-chunk-size`）是下载参数，在 `engine/ytdlp.rs` 的 `download_args` 里，用这里的 [`is_link`] 认链接。

use super::{Cx, Login, Site};
use crate::engine::ytdlp::{self, default_entry_title, Probed};
use crate::errors::{self, ErrorCode, Failure};
use crate::model::{Entry, PlaylistRef};
use crate::tools::Toolbox;
use futures_util::future::BoxFuture;
use crate::tr;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// 哔哩哔哩的链接（`bilibili.com`、它的子域名、`b23.tv`）
pub fn is_link(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else { return false };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    host == "bilibili.com" || host.ends_with(".bilibili.com") || host == "b23.tv"
}

/// B 站多 P 视频：链接里没写 `?p=` 时把各 P 都列出来让用户选（FIXES 第 18 项）；写了就只读那一 P
pub fn parts(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url.trim()) else { return false };
    let host = u.host_str().unwrap_or("").to_ascii_lowercase();
    (host == "bilibili.com" || host.ends_with(".bilibili.com")) && u.path().starts_with("/video/") && !u.query_pairs().any(|(k, _)| k == "p")
}

/// B 站 `…/video/BV…?p=2`：这一 P 属于哪个分 P 视频（整套的地址就是去掉 p 参数）
pub fn set_of(url: &str) -> Option<PlaylistRef> {
    let mut u = url::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.to_ascii_lowercase();
    if !(host == "bilibili.com" || host.ends_with(".bilibili.com")) || !u.path().starts_with("/video/") {
        return None;
    }
    let p = u.query_pairs().find(|(k, _)| k == "p").map(|(_, v)| v.to_string())?;
    let index = p.parse::<u32>().ok()?;
    let id = u.path().trim_start_matches("/video/").trim_end_matches('/').to_string();
    let rest: Vec<(String, String)> = u.query_pairs().filter(|(k, _)| k != "p").map(|(k, v)| (k.to_string(), v.to_string())).collect();
    u.set_query(None);
    if !rest.is_empty() {
        u.query_pairs_mut().extend_pairs(rest);
    }
    Some(PlaylistRef { id, url: u.to_string(), index: Some(index), ..Default::default() })
}

/// 分 P 视频的标题里，这一 P 自己的那段：「整套的标题 p19 课本解读」→「p19 课本解读」。yt-dlp 就是这样拼的。
/// 第几 P 看地址里的 `?p=`，没有就看视频编号（`BV…_p19`）
pub fn part_of<'a>(title: &'a str, url: &str, id: Option<&str>) -> Option<&'a str> {
    if !is_link(url) {
        return None;
    }
    let n = set_of(url).and_then(|s| s.index).or_else(|| id?.rsplit_once("_p")?.1.parse().ok())?;
    let mark = format!(" p{n:02}");
    let at = title.match_indices(&mark).map(|(i, _)| i).find(|i| title[i + mark.len()..].chars().next().is_none_or(char::is_whitespace))?;
    Some(title[at..].trim())
}

/// B 站写了 `?p=` 的链接：再读一次分 P 列表，知道一共几 P（界面上写「第 2 P，共 5 P」，可以去选别的）。
/// 只有 1 P 的（分享链接常带 `?p=1`）不算分 P 视频；列表读不到时照旧，只是不写共几 P
pub async fn set(http: &reqwest::Client, url: &str) -> Option<PlaylistRef> {
    let mut set = set_of(url)?;
    let api = format!("https://api.bilibili.com/x/player/pagelist?bvid={}", set.id);
    let v: Option<Value> = async { http.get(&api).timeout(Duration::from_secs(10)).send().await.ok()?.json::<Value>().await.ok() }.await;
    set.count = v.as_ref().and_then(pagelist_count);
    (set.count != Some(1)).then_some(set)
}

/// B 站分 P 列表接口（`x/player/pagelist`）回来的 JSON → 一共几 P
pub fn pagelist_count(v: &Value) -> Option<u32> {
    if v.get("code").and_then(Value::as_i64).unwrap_or(0) != 0 {
        return None;
    }
    let n = v.get("data")?.as_array()?.len() as u32;
    (n > 0).then_some(n)
}

/// 分 P 列表里各条的名字、时长、封面：从分 P 接口补上（yt-dlp 只给「第 n 个」）
pub async fn name_parts(http: &reqwest::Client, url: &str, entries: &mut [Entry]) {
    let Some(bv) = url::Url::parse(url).ok().and_then(|u| u.path_segments().and_then(|mut s| s.nth(1).map(str::to_string))) else { return };
    let api = format!("https://api.bilibili.com/x/player/pagelist?bvid={bv}");
    let pages: Option<Vec<Value>> = async { http.get(&api).timeout(Duration::from_secs(10)).send().await.ok()?.json::<Value>().await.ok()?.get("data")?.as_array().cloned() }.await;
    for e in entries.iter_mut() {
        let p = pages.as_ref().and_then(|ps| ps.iter().find(|x| x.get("page").and_then(Value::as_u64) == Some(e.n as u64)));
        let part = p.and_then(|x| x.get("part")).and_then(Value::as_str).filter(|s| !s.is_empty());
        e.title = match part {
            Some(t) => format!("P{} {t}", e.n),
            None if e.title == default_entry_title(e.n) => format!("P{}", e.n),
            None => e.title.clone(),
        };
        if e.dur.is_none() {
            e.dur = p.and_then(|x| x.get("duration")).and_then(Value::as_f64);
        }
        if e.thumb.is_none() {
            e.thumb = p.and_then(|x| x.get("first_frame")).and_then(Value::as_str).map(str::to_string);
        }
    }
}

// ---- yt-dlp 请求到的网页（`--write-pages`）里有、它没交出来的几样 ----

/// 单个视频属于哪个合集，先记在 yt-dlp 的结果里的这个键上，`probe_generic` 用 [`take_season`] 取走
const SEASON_KEY: &str = "captae_season";
/// 一份网页最多读多大（看视频页 500 KB 左右）
const PAGE_MAX: u64 = 8 * 1024 * 1024;

/// 读这个链接时让 yt-dlp 把请求到的网页存到哪：B 站的链接、yt-dlp 是单独的程序（手机上不是）时给一个临时文件夹，用完自己删。
/// yt-dlp 只会存到当前目录，所以要换它的当前目录；程序或数据目录是相对路径（只有开发时会这样）就不换，照旧没有标题
pub fn pages_dir(tools: &Toolbox, url: &str) -> Option<PagesDir> {
    if !is_link(url) || tools.runner.kind() != "desktop" || tools.data_dir.as_ref().is_some_and(|d| !d.is_absolute()) {
        return None;
    }
    if !tools.path(crate::tools::Tool::YtDlp).ok()?.is_absolute() {
        return None;
    }
    PagesDir::new()
}

/// 放网页的临时文件夹：带着登录状态读时，网页里有这个账号能看到的内容，所以只给自己读，用完（包括中途取消）就删
pub struct PagesDir(PathBuf);

impl PagesDir {
    fn new() -> Option<PagesDir> {
        static N: AtomicU64 = AtomicU64::new(0);
        let d = std::env::temp_dir().join(format!("captae-pages-{}-{}-{}", std::process::id(), crate::util::now_ms(), N.fetch_add(1, Ordering::Relaxed)));
        #[allow(unused_mut)]
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b.create(&d).ok()?;
        Some(PagesDir(d))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for PagesDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 存下来的网页和接口回复 → JSON（网页取里面的 `__INITIAL_STATE__`）
pub fn read_pages(dir: &Path) -> Vec<Value> {
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() <= PAGE_MAX)).map(|e| e.path()).collect();
    files.sort();
    files.iter().filter_map(|f| page_json(&String::from_utf8_lossy(&std::fs::read(f).ok()?))).collect()
}

fn page_json(text: &str) -> Option<Value> {
    const STATE: &str = "__INITIAL_STATE__=";
    let t = text.trim_start();
    let t = if t.starts_with('{') { t } else { &t[t.find(STATE)? + STATE.len()..] };
    // 网页里 JSON 后面还跟着脚本：只读第一个值
    serde_json::Deserializer::from_str(t).into_iter::<Value>().next()?.ok()
}

fn text<'a>(o: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    o.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn cover(o: &Map<String, Value>) -> Option<String> {
    let u = text(o, "pic").or_else(|| text(o, "cover"))?;
    Some(match u.strip_prefix("http://").or_else(|| u.strip_prefix("//")) {
        Some(rest) => format!("https://{rest}"),
        None => u.to_string(),
    })
}

/// 时长：秒数（合集、收藏夹），或者「12:34」（UP 主的视频）
fn seconds(o: &Map<String, Value>) -> Option<f64> {
    o.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0).or_else(|| crate::model::Section::parse_time(text(o, "length")?))
}

/// 一条视频的标题、时长、封面
#[derive(Debug, Clone, PartialEq)]
struct Named {
    title: String,
    dur: Option<f64>,
    thumb: Option<String>,
}

/// 从接口回复里找出每条视频：键和 yt-dlp 给的条目编号一样（BV 号、番剧一集的编号、空间里收起来的合集是「UP 主_合集」）
fn collect(v: &Value, out: &mut HashMap<String, Named>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| collect(x, out)),
        Value::Object(o) => {
            if let Some(title) = text(o, "title") {
                let named = |title: String, dur: Option<f64>| Named { title, dur, thumb: cover(o) };
                if let Some(long) = o.get("long_title").and_then(Value::as_str) {
                    // 番剧的一集：title 是第几话，long_title 是这一话的名字；时长是毫秒
                    if let Some(id) = o.get("id").or_else(|| o.get("ep_id")).and_then(Value::as_u64) {
                        out.entry(id.to_string()).or_insert_with(|| named(format!("{title} {}", long.trim()).trim().to_string(), o.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0).map(|d| d / 1000.0)));
                    }
                } else if let Some(bv) = text(o, "bvid").or_else(|| text(o, "bv_id")) {
                    out.entry(bv.to_string()).or_insert_with(|| named(title.to_string(), seconds(o)));
                    if let (Some(mid), Some(meta)) = (o.get("mid").and_then(Value::as_u64), o.get("meta").and_then(Value::as_object)) {
                        if let (Some(id), Some(t)) = (meta.get("id").and_then(Value::as_u64), text(meta, "title")) {
                            out.entry(format!("{mid}_{id}")).or_insert_with(|| named(t.to_string(), None));
                        }
                    }
                }
            }
            o.values().for_each(|x| collect(x, out));
        }
        _ => {}
    }
}

/// UP 主的视频列表没有名字：用 UP 主的名字（和别人合作的视频作者写的可能是别人，所以要对上编号）
fn owner(pages: &[Value], mid: &str) -> Option<String> {
    pages.iter().filter_map(|p| p.pointer("/data/list/vlist")?.as_array()).flatten().find(|x| x.get("mid").and_then(Value::as_u64).is_some_and(|m| m.to_string() == mid)).and_then(|x| text(x.as_object()?, "author").map(str::to_string))
}

/// 视频属于哪个合集：看视频页的 `ugc_season`
fn season_of(pages: &[Value], bv: &str) -> Option<PlaylistRef> {
    let s = pages.iter().find_map(|p| ["/videoData/ugc_season", "/data/ugc_season", "/data/View/ugc_season"].iter().find_map(|k| p.pointer(k)).filter(|s| s.is_object()))?;
    let (id, mid) = (s.get("id")?.as_u64()?, s.get("mid")?.as_u64()?);
    let all: Vec<&str> = s.get("sections")?.as_array()?.iter().filter_map(|x| x.get("episodes")?.as_array()).flatten().filter_map(|e| e.get("bvid")?.as_str()).collect();
    let count = s.get("ep_count").and_then(Value::as_u64).map(|n| n as u32).filter(|n| *n > 0).unwrap_or(all.len() as u32);
    // 合集里只有它自己：没有别的可下
    (count > 1).then(|| PlaylistRef {
        id: id.to_string(),
        url: format!("https://space.bilibili.com/{mid}/lists/{id}?type=season"),
        count: Some(count),
        index: all.iter().position(|x| *x == bv).map(|i| i as u32 + 1),
        title: s.as_object().and_then(|o| text(o, "title")).map(str::to_string),
    })
}

/// 用存下来的网页补 yt-dlp 的结果：列表里没有标题的条目补上标题、时长、封面；单个视频记下它属于哪个合集
pub fn fill(v: &mut Value, pages: &[Value]) {
    let Some(o) = v.as_object_mut() else { return };
    let id = o.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    if !o.get("entries").is_some_and(Value::is_array) {
        if let Some(s) = season_of(pages, &id).and_then(|s| serde_json::to_value(s).ok()) {
            o.insert(SEASON_KEY.into(), s);
        }
        return;
    }
    if text(o, "title").is_none() {
        if let Some(name) = owner(pages, &id) {
            o.insert("title".into(), name.into());
        }
    }
    let mut names = HashMap::new();
    pages.iter().for_each(|p| collect(p, &mut names));
    for e in o.get_mut("entries").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        let Some(n) = text(e, "id").and_then(|id| names.get(id)) else { continue };
        if text(e, "title").is_none() {
            e.insert("title".into(), n.title.clone().into());
        }
        if e.get("duration").and_then(Value::as_f64).is_none() {
            if let Some(d) = n.dur {
                e.insert("duration".into(), d.into());
            }
        }
        if text(e, "thumbnail").is_none() {
            if let Some(t) = &n.thumb {
                e.insert("thumbnail".into(), t.clone().into());
            }
        }
    }
}

/// 取走 [`fill`] 记下的合集
pub fn take_season(raw: &mut Value) -> Option<PlaylistRef> {
    serde_json::from_value(raw.as_object_mut()?.remove(SEASON_KEY)?).ok()
}

/// 番剧里的一集（`/bangumi/play/ep<编号>`）的编号
fn bangumi_ep(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    let ep = u.path().strip_prefix("/bangumi/play/ep")?.trim_end_matches('/');
    (is_link(url) && !ep.is_empty() && ep.chars().all(|c| c.is_ascii_digit())).then(|| ep.to_string())
}

/// 番剧的接口（`pgc/view/web/season`）回来的 JSON → 这一集属于哪一季
fn bangumi_season(v: &Value, ep: &str) -> Option<PlaylistRef> {
    let r = v.get("result")?;
    let id = r.get("season_id")?.as_u64()?;
    let eps = r.get("episodes")?.as_array()?;
    let at = |k: &str| eps.iter().position(|e| e.get(k).and_then(Value::as_u64).is_some_and(|x| x.to_string() == ep));
    (eps.len() > 1).then(|| PlaylistRef {
        id: id.to_string(),
        url: format!("https://www.bilibili.com/bangumi/play/ss{id}"),
        count: Some(eps.len() as u32),
        index: at("ep_id").or_else(|| at("id")).map(|i| i as u32 + 1),
        title: r.as_object().and_then(|o| text(o, "title")).map(str::to_string),
    })
}

/// 单个视频属于哪个列表：分 P 视频里的一 P，或者番剧里的一集（合集读网页时就知道了，不用另外问）
async fn list_of(http: &reqwest::Client, url: &str) -> Option<PlaylistRef> {
    let Some(ep) = bangumi_ep(url) else { return set(http, url).await };
    let api = format!("https://api.bilibili.com/pgc/view/web/season?ep_id={ep}");
    let v: Value = http.get(&api).timeout(Duration::from_secs(10)).send().await.ok()?.json().await.ok()?;
    bangumi_season(&v, &ep)
}


// ------------------------------------------------------------------ 直播间

/// 直播间的房间号：`live.bilibili.com/<房间号>`（短号也行）、`/h5/<房间号>`、`/blanc/<房间号>`
pub fn room_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    if !u.host_str()?.eq_ignore_ascii_case("live.bilibili.com") {
        return None;
    }
    let p: Vec<&str> = u.path_segments()?.filter(|x| !x.is_empty()).collect();
    let id = match p.as_slice() {
        ["h5" | "blanc", id, ..] | [id, ..] => *id,
        _ => return None,
    };
    (!id.is_empty() && id.len() <= 20 && id.chars().all(|c| c.is_ascii_digit())).then(|| id.to_string())
}

/// 直播间现在的样子
#[derive(Debug, Clone, Default)]
pub struct Room {
    /// 长号（同一个直播间有短号的，两个号读出来是同一个）
    pub id: String,
    pub uid: i64,
    pub title: String,
    pub cover: Option<String>,
    /// 正在播的这一场什么时候开始的（网站给的字，每次开播都变）；没在播是 None。轮播投稿视频的不算在播
    pub since: Option<String>,
}

async fn api(http: &reqwest::Client, path: &str) -> Result<Value, Failure> {
    let host = crate::live::test_origin().unwrap_or_else(|| "https://api.live.bilibili.com".into());
    let url = format!("{host}{path}");
    let fail = |e: reqwest::Error| errors::from_anyhow(&anyhow::Error::new(e), &url);
    let r = http.get(&url).header("Referer", "https://live.bilibili.com/").timeout(Duration::from_secs(20)).send().await.map_err(fail)?;
    if matches!(r.status().as_u16(), 412 | 429) {
        return Err(Failure::new(ErrorCode::RateLimited, tr!("哔哩哔哩嫌查得太勤，过一会儿再查"), format!("{url}: {}", r.status())));
    }
    r.json().await.map_err(fail)
}

/// 查一个直播间（`room/v1/Room/get_info`，不用登录）
pub async fn room(http: &reqwest::Client, id: &str) -> Result<Room, Failure> {
    room_of(&api(http, &format!("/room/v1/Room/get_info?room_id={id}")).await?, id)
}

fn room_of(v: &Value, id: &str) -> Result<Room, Failure> {
    let code = v["code"].as_i64().unwrap_or(-1);
    let d = &v["data"];
    let Some(room) = d["room_id"].as_i64().filter(|_| code == 0) else {
        let raw = format!("bilibili live {id}: code={code} {}", v["message"].as_str().unwrap_or_default());
        // 1：没有这个房间；别的多半是被风控了，不能当成房间没了
        return Err(if code == 1 { Failure::new(ErrorCode::Unavailable, tr!("没有找到这个哔哩哔哩直播间，检查一下链接"), raw) } else { Failure::new(ErrorCode::NeedVerify, tr!("哔哩哔哩没有返回直播间的信息，过一会儿再试"), raw) });
    };
    let s = |k: &str| d[k].as_str().map(str::trim).filter(|x| !x.is_empty()).map(str::to_string);
    Ok(Room {
        id: room.to_string(),
        uid: d["uid"].as_i64().unwrap_or(0),
        title: s("title").unwrap_or_default(),
        cover: s("user_cover").or_else(|| s("keyframe")),
        since: (d["live_status"].as_i64() == Some(1)).then(|| s("live_time")).flatten(),
    })
}

/// 主播的名字和头像
pub async fn anchor(http: &reqwest::Client, uid: i64) -> Result<(String, Option<String>), Failure> {
    let v = api(http, &format!("/live_user/v1/Master/info?uid={uid}")).await?;
    let i = &v["data"]["info"];
    match i["uname"].as_str().filter(|n| !n.is_empty()) {
        Some(n) => Ok((n.to_string(), i["face"].as_str().filter(|f| !f.is_empty()).map(str::to_string))),
        None => Err(Failure::new(ErrorCode::Unknown, tr!("没有读到主播的名字"), format!("bilibili live: Master/info {uid}: {}", v["code"]))),
    }
}

/// 直播的各档补上高度。yt-dlp 只给档位的名字、不给分辨率，选「1080p」「720p」就一档都对不上，总是录最高的；
/// 存 MP4 时又先挑 H.264，哪场直播的 4K 只有 HEVC 就会录成 1080p。按网站给这一档的叫法填（竖屏的填短边），原画多半是 1080p
fn name_heights(raw: &mut Value) {
    for f in raw.get_mut("formats").and_then(Value::as_array_mut).into_iter().flatten() {
        if f["height"].is_u64() {
            continue;
        }
        // 同一档有几条线路时，yt-dlp 在后面加编号：`source-3`
        let h = match f["format_id"].as_str().and_then(|id| id.split('-').next()) {
            Some("dolby" | "4K") => 2160,
            Some("source" | "blue_ray") => 1080,
            Some("ultra_high_res") => 720,
            Some("high_res") => 480,
            Some("low") => 360,
            _ => continue,
        };
        f["height"] = json!(h);
    }
}

/// 哔哩哔哩的站点模块：自己不读（交给 yt-dlp），只在 yt-dlp 前后补上分 P 的几样
pub struct Bilibili;

impl Site for Bilibili {
    fn key(&self) -> &'static str {
        "bilibili"
    }

    fn matches(&self, url: &str) -> bool {
        is_link(url)
    }

    fn login(&self) -> Login {
        Login::Optional
    }

    /// 视频交给 yt-dlp。直播间也是它读，读到以后补上主播的名字（yt-dlp 只给直播间的标题，录下来的文件看不出是谁的）
    fn probe<'a>(&'a self, cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
        Box::pin(async move {
            let id = room_id(url)?;
            // 读不到（被风控、网断了）的话照旧全交给 yt-dlp
            let known = async {
                let r = room(cx.http, &id).await?;
                let who = anchor(cx.http, r.uid).await?;
                Ok::<_, Failure>((r, who))
            }
            .await;
            if let Ok((r, (name, face))) = &known {
                if r.since.is_none() {
                    return Some(Err(crate::live::not_live("哔哩哔哩", name, face.clone(), format!("bilibili live {id}: not live"))));
                }
            }
            let mut r = ytdlp::probe_generic(cx, url).await;
            if let Ok(Probed::Video { info, raw, .. }) = &mut r {
                name_heights(raw);
                if let Ok((_, name)) = &known {
                    let title = crate::live::name_title(&name.0, raw["title"].as_str().unwrap_or_default());
                    for k in ["uploader", "channel"] {
                        raw[k] = json!(name.0);
                    }
                    raw["title"] = json!(title);
                    *info = ytdlp::info_from_json(raw);
                }
            }
            Some(r)
        })
    }

    fn keeps_playlist(&self, url: &str) -> bool {
        parts(url)
    }

    fn playlist_of<'a>(&'a self, http: &'a reqwest::Client, url: &'a str) -> BoxFuture<'a, Option<PlaylistRef>> {
        Box::pin(list_of(http, url))
    }

    fn name_entries<'a>(&'a self, http: &'a reqwest::Client, url: &'a str, entries: &'a mut [Entry]) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if parts(url) {
                name_parts(http, url, entries).await;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// yt-dlp 列合集只给编号：标题、时长、封面从存下来的接口回复里补（四种接口的字段名都不一样，2026-12-30 照真的回复写）
    #[test]
    fn fills_list_entries() {
        let entry = |id: &str| json!({"_type": "url", "id": id, "title": null, "url": format!("https://www.bilibili.com/video/{id}")});
        let mut v = json!({"_type": "playlist", "id": "2142762_3662502", "title": "合集·黑神话", "entries": [entry("BV1a"), entry("BV1b"), entry("BV1c"), entry("2_77"), entry("BV1none")]});
        let pages = [
            json!({"code": 0, "data": {"archives": [{"bvid": "BV1a", "title": "01 序章", "duration": 850, "pic": "http://i0.hdslb.com/a.jpg"}]}}),
            json!({"data": {"media_list": [{"id": 5, "bv_id": "BV1b", "title": "收藏夹里的", "duration": 60, "cover": "//i0.hdslb.com/b.jpg"}]}}),
            json!({"data": {"list": {"vlist": [{"bvid": "BV1c", "title": "空间里的", "length": "12:34", "pic": "https://i0.hdslb.com/c.jpg", "mid": 2, "author": "某人", "meta": {"id": 77, "title": "合集·直播回放"}}]}}}),
        ];
        fill(&mut v, &pages);
        let e = &v["entries"];
        assert_eq!((e[0]["title"].as_str(), e[0]["duration"].as_f64(), e[0]["thumbnail"].as_str()), (Some("01 序章"), Some(850.0), Some("https://i0.hdslb.com/a.jpg")));
        assert_eq!((e[1]["title"].as_str(), e[1]["thumbnail"].as_str()), (Some("收藏夹里的"), Some("https://i0.hdslb.com/b.jpg")));
        assert_eq!((e[2]["title"].as_str(), e[2]["duration"].as_f64()), (Some("空间里的"), Some(754.0)));
        assert_eq!(e[3]["title"], "合集·直播回放");
        assert!(e[4]["title"].is_null());
        assert_eq!(v["title"], "合集·黑神话");
        // UP 主的空间：yt-dlp 连列表的名字都没有
        let mut space = json!({"_type": "playlist", "id": "2", "title": null, "entries": [entry("BV1c")]});
        fill(&mut space, &pages);
        assert_eq!(space["title"], "某人");
        // 番剧：第几话在 title，名字在 long_title，时长是毫秒
        let mut ss = json!({"_type": "playlist", "id": "26801", "title": "鬼灭之刃", "entries": [{"_type": "url", "id": "267851", "title": null}]});
        fill(&mut ss, &[json!({"result": {"main_section": {"episodes": [{"id": 267851, "title": "1", "long_title": "残酷", "duration": 1426000, "cover": "http://i0.hdslb.com/e.jpg"}]}}})]);
        assert_eq!((ss["entries"][0]["title"].as_str(), ss["entries"][0]["duration"].as_f64()), (Some("1 残酷"), Some(1426.0)));
    }

    /// 单个视频在合集里：记下合集的地址、名字、第几个；取走以后结果里不留痕迹
    #[test]
    fn season_of_one_video() {
        let season = json!({"id": 3662502, "mid": 2142762, "title": "黑神话", "ep_count": 3, "sections": [{"episodes": [{"bvid": "BV1a"}]}, {"episodes": [{"bvid": "BV1b"}, {"bvid": "BV1c"}]}]});
        let html = format!("<html><script>window.__INITIAL_STATE__={};(function(){{var s;}}())</script>", json!({"videoData": {"bvid": "BV1b", "ugc_season": season}}));
        let page = page_json(&html).unwrap();
        let mut v = json!({"id": "BV1b", "title": "x", "formats": []});
        fill(&mut v, &[page]);
        let s = take_season(&mut v).unwrap();
        assert_eq!((s.url.as_str(), s.count, s.index, s.title.as_deref()), ("https://space.bilibili.com/2142762/lists/3662502?type=season", Some(3), Some(2), Some("黑神话")));
        assert_eq!(v, json!({"id": "BV1b", "title": "x", "formats": []}));
        // 不在合集里、读到的是错误页
        fill(&mut v, &[json!({"videoData": {"bvid": "BV1b"}})]);
        assert!(take_season(&mut v).is_none());
        assert!(page_json("<html>错误：412</html>").is_none());
    }

    #[test]
    fn bangumi() {
        assert_eq!(bangumi_ep("https://www.bilibili.com/bangumi/play/ep267852?from=x").as_deref(), Some("267852"));
        assert_eq!(bangumi_ep("https://www.bilibili.com/bangumi/play/ss26801"), None);
        let v = json!({"code": 0, "result": {"season_id": 26801, "title": "鬼灭之刃", "episodes": [{"ep_id": 267851}, {"ep_id": 267852}]}});
        let s = bangumi_season(&v, "267852").unwrap();
        assert_eq!((s.url.as_str(), s.count, s.index), ("https://www.bilibili.com/bangumi/play/ss26801", Some(2), Some(2)));
        assert!(bangumi_season(&json!({"code": -404}), "1").is_none());
    }

    #[test]
    fn part_names() {
        let u = "https://www.bilibili.com/video/BV1LpD3YsETa?p=2";
        assert_eq!(part_of("一套课 p02 第二讲", u, None), Some("p02 第二讲"));
        assert_eq!(part_of("一套课 p02", u, None), Some("p02"));
        assert_eq!(part_of("一套课 p12 第十二讲", "https://www.bilibili.com/video/BV1LpD3YsETa", Some("BV1LpD3YsETa_p12")), Some("p12 第十二讲"));
        assert_eq!(part_of("一套课 p120 第 120 讲", "https://www.bilibili.com/video/BV1LpD3YsETa?p=120", None), Some("p120 第 120 讲"));
        // 对不上第几 P 的、不是分 P 的、别的网站的都不算
        assert_eq!(part_of("一套课 p03 第三讲", u, None), None);
        assert_eq!(part_of("一套课 p022", u, None), None);
        assert_eq!(part_of("一个视频 p02 花絮", "https://www.bilibili.com/video/BV1LpD3YsETa", Some("BV1LpD3YsETa")), None);
        assert_eq!(part_of("A p02 b", "https://example.com/video/x?p=2", None), None);
    }

    #[test]
    fn live_heights() {
        let mut v = json!({"formats": [
            {"format_id": "ultra_high_res-0"}, {"format_id": "blue_ray"}, {"format_id": "source-3"}, {"format_id": "4K-1"},
            {"format_id": "4K-2", "height": 1440}, {"format_id": "hls-1"}
        ]});
        name_heights(&mut v);
        let h: Vec<_> = v["formats"].as_array().unwrap().iter().map(|f| f["height"].as_u64()).collect();
        assert_eq!(h, [Some(720), Some(1080), Some(1080), Some(2160), Some(1440), None]);
        let mut none = json!({"title": "a"});
        name_heights(&mut none);
        assert_eq!(none, json!({"title": "a"}));
    }

    #[test]
    fn live_rooms() {
        for (u, id) in [("https://live.bilibili.com/545068?spm=1", "545068"), ("https://live.bilibili.com/h5/6", "6"), ("https://live.bilibili.com/blanc/6?x", "6")] {
            assert_eq!(room_id(u).as_deref(), Some(id), "{u}");
        }
        for u in ["https://live.bilibili.com/", "https://live.bilibili.com/p/eden/area-tags", "https://www.bilibili.com/video/BV1xx411c7mD", "https://live.douyin.com/80017709309"] {
            assert_eq!(room_id(u), None, "{u}");
        }
        let v = |st: i64| json!({"code": 0, "data": {"room_id": 7734200, "uid": 50329118, "title": "恭喜", "user_cover": "https://i0.hdslb.com/a.jpg", "live_status": st, "live_time": if st == 1 { "2026-12-30 13:30:16" } else { "0000-00-00 00:00:00" }}});
        let on = room_of(&v(1), "6").unwrap();
        assert_eq!((on.id.as_str(), on.since.as_deref()), ("7734200", Some("2026-12-30 13:30:16")));
        // 2 是轮播投稿视频，不算开播
        assert_eq!((room_of(&v(2), "6").unwrap().since, room_of(&v(0), "6").unwrap().since), (None, None));
        assert_eq!(room_of(&json!({"code": 1, "message": "未找到该房间", "data": []}), "9").unwrap_err().code, ErrorCode::Unavailable);
        assert_eq!(room_of(&json!({"code": -352, "message": "-352"}), "9").unwrap_err().code, ErrorCode::NeedVerify);
    }
}
