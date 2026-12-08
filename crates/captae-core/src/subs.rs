//! 订阅（2026-11-30，第 8 批，参考 sdown）：关注 YouTube、哔哩哔哩的频道和播放列表、播客的 RSS，Captae 开着时每 6 小时查一次有没有新的。
//!
//! - 两张表在素材库同一个 SQLite 里（library.rs 的 SCHEMA）：`subs`（订阅）、`sub_items`（订阅里出过的条目，`UNIQUE(sub_id, item_key)`）。
//! - 读列表用现成的 `ytdlp::probe_url`（`--flat-playlist`，频道和播客只查最新 30 条、播放列表最多 MAX_ENTRIES 条；YouTube 频道主页会自己转去「视频」标签）。
//!   播客的 RSS 也交给 yt-dlp（它的通用提取器把每一集的 enclosure 当成列表里的一条），不另加 XML 的依赖。
//! - 条目的时间：`--flat-playlist` 不给发布时间，用 Captae 第一次看到它的时间。
//! - 第一次订阅时已经有的都记成 `old`（看过了，不出现在列表里），以后查到的才是 `new`。
//! - 状态：new（新出的）、queued（加进下载了，记着任务编号）、done（下完了，记着素材编号）、failed（自动下载没下成）、skipped（不要了）、old。
//! - 一次只查一个订阅（每个订阅单独占着，正在查的跳过）；新条目用 INSERT OR IGNORE，同时查也不会重复。连着失败 3 次标「查不了」，原因写清楚。
//! - 自动下载的订阅：查到新的直接用 `Core::add` 加任务（来源记 `subs`），用这个订阅选的格式；任务完成或失败时按任务编号回写（`on_job_end`）。

use crate::engine::ytdlp;
use crate::queue::Core;
use crate::tr;
use anyhow::{anyhow, bail, Result};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

/// 多久查一次（小时）
pub const EVERY_HOURS: i64 = 6;
/// 连着失败几次标「查不了」
const FAILS_SHOWN: i64 = 3;
/// 订阅页列出来的条目最多几个（old 不算）
const SHOW_ITEMS: i64 = 400;

/// 列表是什么：频道、播放列表、播客才能订阅；多视频帖子（X、Instagram 一条里几个视频）是 post
pub fn list_kind(url: &str) -> &'static str {
    let Ok(u) = url::Url::parse(url.trim()) else { return "post" };
    let h = u.host_str().unwrap_or("").trim_start_matches("www.").to_ascii_lowercase();
    let p = u.path().to_ascii_lowercase();
    let under = |d: &str| h == d || h.ends_with(&format!(".{d}"));
    if p.ends_with(".xml") || p.ends_with(".rss") || p.contains("/feed") || p.contains("/rss") || u.query().is_some_and(|q| q.contains("format=rss")) {
        return "podcast";
    }
    if under("youtube.com") {
        if u.query_pairs().any(|(k, _)| k == "list") && !p.starts_with("/watch") || p.starts_with("/playlist") {
            return "playlist";
        }
        if p.starts_with("/@") || p.starts_with("/channel/") || p.starts_with("/c/") || p.starts_with("/user/") {
            return "channel";
        }
        return "post";
    }
    if under("bilibili.com") {
        if h.starts_with("space.") {
            // 个人空间里的合集、收藏夹是播放列表，空间本身是频道（UP 主）
            return if p.contains("/channel/") || p.contains("/favlist") || p.contains("/lists/") { "playlist" } else { "channel" };
        }
        if p.contains("/medialist/") || p.contains("/list/") {
            return "playlist";
        }
        return "post";
    }
    if under("soundcloud.com") || under("vimeo.com") || under("twitch.tv") {
        return "channel";
    }
    "post"
}

/// 订阅能选的格式（和界面 downloads/model.ts 的 FmtChoice 一样）
pub const FMTS: [&str; 9] = ["best", "1080p", "720p", "mp3", "webm", "mkv", "keep", "aac", "flac"];

/// 订阅选的格式 → 下载请求的 (清晰度, 格式, 只要声音)。和界面 downloads/model.ts 的 FMT 一样
pub fn fmt_req(fmt: &str) -> (Option<String>, Option<String>, bool) {
    match fmt {
        "1080p" => (Some("1080p".into()), Some("MP4".into()), false),
        "720p" => (Some("720p".into()), Some("MP4".into()), false),
        "mp3" => (None, Some("MP3".into()), true),
        "aac" => (None, Some("AAC".into()), true),
        "flac" => (None, Some("FLAC".into()), true),
        "webm" => (None, Some("WebM".into()), false),
        "mkv" => (None, Some("MKV".into()), false),
        "keep" => (None, Some("保持原格式".into()), false),
        _ => (None, Some("MP4".into()), false),
    }
}

/// 只认 FMTS 里的（存进别的值，订阅页显示格式时会出错）
fn check_fmt(fmt: &str) -> Result<()> {
    if FMTS.contains(&fmt) {
        Ok(())
    } else {
        bail!("unknown subscription format: {fmt}")
    }
}

fn now() -> i64 {
    crate::util::now_ms()
}

/// 一次查出的新条目超过这么多就不自动下载，只记成新的、提醒一声：网站改了条目链接的写法、播客换了托管时，
/// 整个列表都可能被当成新的，不能一下子加进几百个下载
const AUTO_MAX: usize = 10;

/// 正在查的订阅（同一个订阅不同时查两遍）
static BUSY: Mutex<Option<HashSet<i64>>> = Mutex::new(None);

struct Busy(i64);
impl Busy {
    fn take(id: i64) -> Option<Busy> {
        let mut b = BUSY.lock().unwrap();
        b.get_or_insert_with(HashSet::new).insert(id).then_some(Busy(id))
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(b) = BUSY.lock().unwrap().as_mut() {
            b.remove(&self.0);
        }
    }
}

/// 读到的列表：标题、列表编号（查重用）、条目（最新的在前）
struct Listing {
    title: Option<String>,
    id: Option<String>,
    entries: Vec<crate::model::Entry>,
}

/// 频道、播客订阅每次只拉最新的这么多条（最新内容排在最前；B 站空间每页 30 条，只拉 1 页就能避免高频翻页触发 412 风控）
const SUB_RECENT_ENTRIES: u32 = 30;

/// 订阅抓取的条目上限：频道和播客最新在前，只拉最近一页；播放列表/合集可能正序追加在末尾，保持默认上限（MAX_ENTRIES）
fn fetch_limit(url: &str) -> Option<u32> {
    matches!(list_kind(url), "channel" | "podcast").then_some(SUB_RECENT_ENTRIES)
}

/// 订阅抓取失败的提示：普通 `NeedLogin` 补上一句去「设置」登录或读浏览器（`bilibili_risk` 自己已经写明，不重复加）。
fn format_fetch_error(f: &crate::errors::Failure) -> String {
    if f.code == crate::errors::ErrorCode::NeedLogin && f.reason.as_deref() != Some("bilibili_risk") {
        tr!(
            "{reason}。请在「设置」的「已登录的网站」里登录对应网站，或开启「也读取浏览器里的登录状态」后再试",
            reason = f.message
        )
    } else {
        f.message.clone()
    }
}

/// 读一个频道、播放列表、播客现在的条目。是单个视频、图集时报错。
/// 带上登录状态（和下载页粘链接一样）：B 站的空间不带容易被风控，私密的、会员才能看的播放列表也要登录
async fn fetch(core: &Core, url: &str) -> Result<Listing> {
    let tools = core.toolbox();
    let started = std::time::Instant::now();
    let note = |s: String| tracing::info!("订阅 {url}：{s}");
    let headers = BTreeMap::new();
    let max_entries = fetch_limit(url);
    let auth = core.auth_for_url(url, &crate::model::AddRequest::default(), true, false).await;
    let pr = ytdlp::ProbeReq { url, headers: &headers, item: None, max_entries, record_live: false, note: &note, auth: Some(&auth).filter(|a| !a.is_empty()), extra: vec![] };
    let mut res = ytdlp::probe_url(&tools, &core.http(), &pr).await;
    // 读浏览器登录状态失败时提示原因；B 站不降级成未登录残缺抓取，其它公开频道可尝试不带浏览器登录再读一次
    if let (Err(f), Some(b)) = (&res, auth.browser.as_deref()) {
        if let Some(hint) = crate::login::browser_failure_hint(&format!("{}\n{}", f.raw, f.message), b) {
            tracing::warn!("订阅 {url} 读浏览器登录状态失败：{hint}");
            if crate::login::site_key(url).as_deref() == Some("bilibili") {
                bail!("{hint}");
            }
            let fallback = ytdlp::ProbeReq { url, headers: &headers, item: None, max_entries, record_live: false, note: &note, auth: None, extra: vec![] };
            res = ytdlp::probe_url(&tools, &core.http(), &fallback).await;
            if res.is_err() {
                bail!("{hint}");
            }
        }
    }
    match res.map_err(|f| anyhow!(format_fetch_error(&f)))? {
        ytdlp::Probed::List { title, entries, id } => {
            tracing::info!("订阅 {url}：读到 {} 条（{:.1} 秒）", entries.len(), started.elapsed().as_secs_f64());
            Ok(Listing { title, id, entries })
        }
        _ => bail!(tr!("这是一个视频，不是频道、播放列表或播客，订阅不了")),
    }
}

/// 播客那一集的 guid：yt-dlp 读 RSS 时把它塞在地址后面（`#__youtubedl_smuggle=` 里的 force_videoid）
fn smuggled_guid(url: &str) -> Option<String> {
    let frag = url::Url::parse(url).ok()?.fragment()?.to_string();
    let data = url::form_urlencoded::parse(frag.as_bytes()).find(|(k, _)| k == "__youtubedl_smuggle")?.1.to_string();
    let v: Value = serde_json::from_str(&data).ok()?;
    v.get("force_videoid").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

/// 条目认哪个（同一个视频以后再读到还是同一个键）：
/// - 播客：RSS 里那一集的 guid。enclosure 的地址在播客换托管、换统计前缀时会整批变
/// - 有自己编号的（YouTube 的视频编号、B 站的 BV 号）：用编号，yt-dlp 升级改了链接的写法也不变
/// - 编号是 Captae 按排第几补上的（entries_from 里等于 n）：出了新的会整体错位，用地址
fn entry_key(e: &crate::model::Entry) -> String {
    if let Some(g) = smuggled_guid(&e.url) {
        return format!("guid:{g}");
    }
    if !e.id.is_empty() && e.id != e.n.to_string() {
        return format!("id:{}", e.id);
    }
    if !e.url.is_empty() {
        e.url.clone()
    } else {
        e.id.clone()
    }
}

/// 列表的键：网站 + 列表编号。`youtube.com/@X`、`@X/videos`、`/channel/UC…` 读出来是同一个频道编号，认成同一个订阅
fn list_key(url: &str, id: Option<&str>) -> Option<String> {
    let id = id.map(str::trim).filter(|x| !x.is_empty())?;
    Some(format!("{}:{id}", crate::login::site_key(url).unwrap_or_default()))
}

/// 订阅一个频道、播放列表或播客。现在已经有的都算看过，以后出的才算新的。返回订阅编号
pub async fn add(core: &Core, url: &str, mode: &str, fmt: &str) -> Result<i64> {
    check_fmt(fmt)?;
    let url = crate::detect::canonical(url.trim());
    if crate::detect::detect(&url).is_none() {
        bail!(tr!("链接好像不完整，检查一下是不是少复制了开头的 https://"));
    }
    // 认识的网站上的一条帖子（YouTube 的一个视频、X 的一条推文）订阅不了；认不出的网站多半是播客的 RSS，读了再说
    if list_kind(&url) == "post" && crate::login::site_of(&url).is_some() {
        bail!(tr!("这是一条帖子，不是频道、播放列表或播客，订阅不了"));
    }
    if core.lib.with_db(|db| Ok(db.query_row("SELECT id FROM subs WHERE url = ?1", [&url], |r| r.get::<_, i64>(0)).optional()?))?.is_some() {
        bail!(tr!("已经订阅过了"));
    }
    let l = fetch(core, &url).await?;
    let key = list_key(&url, l.id.as_deref());
    insert_sub(core, &url, key, l.title, &l.entries, mode, fmt)
}

/// 订阅写进表：现在的条目都记成 old。同一个链接、同一个列表编号已经订阅过（两次同时提交、换了个写法）：报「已经订阅过了」
fn insert_sub(core: &Core, url: &str, key: Option<String>, title: Option<String>, entries: &[crate::model::Entry], mode: &str, fmt: &str) -> Result<i64> {
    let url = url.to_string();
    let kind = match list_kind(&url) {
        "post" => "playlist",
        k => k,
    };
    let plat = crate::login::site_key(&url).unwrap_or_default();
    // 读频道主页时 probe_url 给标题加了「· 频道里最新的视频」（下载页选条目用）：订阅里只要频道名
    let tail = tr!("{channel} · 频道里最新的视频", channel = "");
    let title = title
        .map(|t| t.strip_suffix(&tail).map(str::to_string).unwrap_or(t))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| url::Url::parse(&url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or(url.clone()));
    let thumb = entries.iter().find_map(|e| e.thumb.clone());
    let at = now();
    core.lib.with_db(|db| {
        let tx = db.unchecked_transaction()?;
        let r = tx.execute(
            "INSERT INTO subs (url, list_key, kind, title, plat, thumb, mode, fmt, created_at, last_check) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![url, key, kind, title, plat, thumb, if mode == "auto" { "auto" } else { "notify" }, fmt, at],
        );
        if let Err(rusqlite::Error::SqliteFailure(e, _)) = &r {
            if e.code == rusqlite::ErrorCode::ConstraintViolation {
                bail!(tr!("已经订阅过了"));
            }
        }
        r?;
        let id = tx.last_insert_rowid();
        for e in entries {
            tx.execute(
                "INSERT OR IGNORE INTO sub_items (sub_id, item_key, url, title, dur, thumb, seen_at, state) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'old')",
                params![id, entry_key(e), e.url, e.title, e.dur.map(crate::util::clock), e.thumb, at],
            )?;
        }
        tx.commit()?;
        Ok(id)
    })
}

/// 查一个订阅：新出的记成 new（自动下载的直接加进下载）。返回（这次新出的条目数，是不是因为一次太多没有自动下载）。正在查的跳过
pub async fn check(core: &Core, id: i64) -> Result<(usize, bool)> {
    let Some(_busy) = Busy::take(id) else { return Ok((0, false)) };
    let Some((url, mode, fmt)) = core.lib.with_db(|db| {
        Ok(db.query_row("SELECT url, mode, fmt FROM subs WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).optional()?)
    })?
    else {
        return Ok((0, false));
    };
    let entries = match fetch(core, &url).await {
        Ok(l) => l.entries,
        Err(e) => {
            // 退出 Captae 时被结束的不算没查成
            if crate::tools::quitting() {
                return Err(e);
            }
            let msg = e.to_string();
            core.lib.with_db(|db| {
                db.execute(
                    "UPDATE subs SET last_check = ?2, fails = fails + 1, error = CASE WHEN fails + 1 >= ?3 THEN ?4 ELSE error END WHERE id = ?1",
                    params![id, now(), FAILS_SHOWN, msg],
                )?;
                Ok(())
            })?;
            tracing::info!("订阅 {id} 没查成：{msg}");
            return Err(e);
        }
    };
    let new_ids = insert_new(core, id, &entries)?;
    let held = mode == "auto" && new_ids.len() > AUTO_MAX;
    if held {
        tracing::info!("订阅 {id} 一次查出 {} 个新的，超过 {AUTO_MAX} 个，不自动下载", new_ids.len());
    } else if mode == "auto" {
        for item in &new_ids {
            let _ = download(core, *item, &fmt);
        }
    }
    Ok((new_ids.len(), held))
}

/// 这次读到的条目里新出的记成 new（INSERT OR IGNORE：已经有的不动，同时查也不会重复），返回新条目的编号
fn insert_new(core: &Core, id: i64, entries: &[crate::model::Entry]) -> Result<Vec<i64>> {
    let at = now();
    core.lib.with_db(|db| {
        let tx = db.unchecked_transaction()?;
        let mut ids = vec![];
        for e in entries {
            let n = tx.execute(
                "INSERT OR IGNORE INTO sub_items (sub_id, item_key, url, title, dur, thumb, seen_at, state) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'new')",
                params![id, entry_key(e), e.url, e.title, e.dur.map(crate::util::clock), e.thumb, at],
            )?;
            if n == 1 {
                ids.push(tx.last_insert_rowid());
            }
        }
        tx.execute("UPDATE subs SET last_check = ?2, fails = 0, error = NULL WHERE id = ?1", params![id, at])?;
        tx.commit()?;
        Ok(ids)
    })
}

/// 一条加进下载（用订阅选的格式）。先把它从 new / failed 改成 queued，改不到说明已经加过了、不再加（双击也只加一个）；
/// 任务带着条目编号（AddRequest.sub_item），Core::add 里记下任务编号；加不上记成 failed
fn download(core: &Core, item: i64, fmt: &str) -> Result<()> {
    let url: Option<String> = core.lib.with_db(|db| {
        if db.execute("UPDATE sub_items SET state = 'queued' WHERE id = ?1 AND state IN ('new', 'failed')", [item])? == 0 {
            return Ok(None);
        }
        Ok(Some(db.query_row("SELECT url FROM sub_items WHERE id = ?1", [item], |r| r.get(0))?))
    })?;
    let Some(url) = url else { return Ok(()) };
    let (quality, format, audio_only) = fmt_req(fmt);
    if let Err(e) = core.add(crate::model::AddRequest { url, quality, format, audio_only, origin: Some("subs".into()), sub_item: Some(item), ..Default::default() }) {
        core.lib.with_db(|db| {
            db.execute("UPDATE sub_items SET state = 'failed' WHERE id = ?1", [item])?;
            Ok(())
        })?;
        return Err(e);
    }
    Ok(())
}

/// 订阅页上对一条做的事：download（加进下载，新的和没下成的都行）、skip（不要了）、new（改回新的）
pub fn item_act(core: &Core, item: i64, act: &str) -> Result<()> {
    match act {
        "download" => {
            let fmt: String = core.lib.with_db(|db| Ok(db.query_row("SELECT s.fmt FROM sub_items i JOIN subs s ON s.id = i.sub_id WHERE i.id = ?1", [item], |r| r.get(0))?))?;
            download(core, item, &fmt)
        }
        "skip" => core.lib.with_db(|db| {
            db.execute("UPDATE sub_items SET state = 'skipped' WHERE id = ?1 AND state = 'new'", [item])?;
            Ok(())
        }),
        "new" => core.lib.with_db(|db| {
            db.execute("UPDATE sub_items SET state = 'new' WHERE id = ?1 AND state = 'skipped'", [item])?;
            Ok(())
        }),
        _ => bail!("unknown act {act}"),
    }
}

/// 改订阅的设置：只提醒 / 自动下载、保存成什么
pub fn update(core: &Core, id: i64, mode: Option<&str>, fmt: Option<&str>) -> Result<()> {
    if let Some(f) = fmt {
        check_fmt(f)?;
    }
    core.lib.with_db(|db| {
        if let Some(m) = mode {
            db.execute("UPDATE subs SET mode = ?2 WHERE id = ?1", params![id, if m == "auto" { "auto" } else { "notify" }])?;
        }
        if let Some(f) = fmt {
            db.execute("UPDATE subs SET fmt = ?2 WHERE id = ?1", params![id, f])?;
        }
        Ok(())
    })
}

/// 取消订阅（条目跟着删掉；已经加进下载、下好的照旧在下载页和素材库里。编号不复用，那些任务回写时找不到条目，不会写到别处）
pub fn remove(core: &Core, id: i64) -> Result<()> {
    core.lib.with_db(|db| {
        db.execute("DELETE FROM sub_items WHERE sub_id = ?1", [id])?;
        db.execute("DELETE FROM subs WHERE id = ?1", [id])?;
        Ok(())
    })
}

/// 新任务带着订阅条目（加进下载、选条目拆出来、重开 Captae 恢复出来）：记下这次的任务编号，订阅页的「查看」用
pub fn on_job_added(core: &Core, item: i64, job_id: i64) {
    let _ = core.lib.with_db(|db| {
        db.execute("UPDATE sub_items SET job_id = ?2 WHERE id = ?1", params![item, job_id])?;
        Ok(())
    });
}

/// 下载任务结束了：订阅里这一条跟着改成 done（带素材编号）或 failed。选条目拆成几个任务的：有一个下完就算下完了
pub fn on_job_end(core: &Core, item: i64, asset_id: Option<i64>, ok: bool) {
    let r = core.lib.with_db(|db| {
        Ok(if ok {
            db.execute("UPDATE sub_items SET state = 'done', asset_id = COALESCE(?2, asset_id) WHERE id = ?1 AND state IN ('queued', 'failed', 'done')", params![item, asset_id])?
        } else {
            db.execute("UPDATE sub_items SET state = 'failed' WHERE id = ?1 AND state = 'queued'", [item])?
        })
    });
    match r {
        Ok(n) if n > 0 => tell(core, vec![]),
        Ok(_) => {}
        Err(e) => tracing::warn!("订阅的条目没回写（条目 {item}）：{e:#}"),
    }
}

/// 订阅加进来的任务还没下完就被取消、删掉了：这一条改回新的（还有别的任务在下它时不动，比如选条目拆出来的另几个）
pub fn on_job_removed(core: &Core, item: i64) {
    if core.jobs().iter().any(|j| j.req.sub_item == Some(item)) {
        return;
    }
    let r = core.lib.with_db(|db| Ok(db.execute("UPDATE sub_items SET state = 'new', job_id = NULL WHERE id = ?1 AND state = 'queued'", [item])?));
    if r.is_ok_and(|n| n > 0) {
        tell(core, vec![]);
    }
}

/// 打开 Captae、队列恢复以后对一遍账：记成 queued 但队列里已经没有它的任务了（任务被删、上次退出时队列没存上）→ 改回新的；
/// 任务编号跟着恢复出来的任务改成这次的编号，队列里没有的清掉（每次打开都重新排，留着「查看」会跳到别的任务）
pub fn reconcile(core: &Core) {
    let live: std::collections::HashMap<i64, i64> = core.jobs().iter().filter_map(|j| j.req.sub_item.map(|i| (i, j.id as i64))).collect();
    let r = core.lib.with_db(|db| {
        let tx = db.unchecked_transaction()?;
        let rows: Vec<(i64, String)> = {
            let mut st = tx.prepare("SELECT id, state FROM sub_items WHERE state = 'queued' OR job_id IS NOT NULL")?;
            let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
            rows
        };
        for (id, state) in rows {
            match live.get(&id) {
                Some(j) => tx.execute("UPDATE sub_items SET job_id = ?2 WHERE id = ?1", params![id, j])?,
                None if state == "queued" => tx.execute("UPDATE sub_items SET state = 'new', job_id = NULL WHERE id = ?1", [id])?,
                None => tx.execute("UPDATE sub_items SET job_id = NULL WHERE id = ?1", [id])?,
            };
        }
        tx.commit()?;
        Ok(())
    });
    if let Err(e) = r {
        tracing::warn!("订阅的条目对账没做成：{e:#}");
    }
}

/// 订阅页要的全部：订阅（带新条目数）、条目（新的全列；别的最近 SHOW_ITEMS 条，old 不算）、多久查一次
pub fn view(core: &Core) -> Result<Value> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct S {
        id: i64,
        title: String,
        url: String,
        plat: String,
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        thumb: Option<String>,
        mode: String,
        fmt: String,
        last_check: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        fresh: i64,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct I {
        id: i64,
        sub: i64,
        title: String,
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        thumb: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        dur: Option<String>,
        at: i64,
        state: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        job_id: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        asset_id: Option<i64>,
    }
    core.lib.with_db(|db| {
        let mut st = db.prepare(
            "SELECT s.id, s.title, s.url, s.plat, s.kind, s.thumb, s.mode, s.fmt, s.last_check, s.error,
                    (SELECT COUNT(*) FROM sub_items i WHERE i.sub_id = s.id AND i.state = 'new')
             FROM subs s ORDER BY s.created_at DESC",
        )?;
        let subs: Vec<S> = st
            .query_map([], |r| {
                Ok(S { id: r.get(0)?, title: r.get(1)?, url: r.get(2)?, plat: r.get(3)?, kind: r.get(4)?, thumb: r.get(5)?, mode: r.get(6)?, fmt: r.get(7)?, last_check: r.get(8)?, error: r.get(9)?, fresh: r.get(10)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        // 新的一条不落（和「新的 · N」、侧栏的数字对得上）；处理过的只要最近的（LIMIT -1 是不限）
        let mut items: Vec<I> = vec![];
        for (cond, limit) in [("state = 'new'", -1), ("state NOT IN ('old', 'new')", SHOW_ITEMS)] {
            let mut st = db.prepare(&format!("SELECT id, sub_id, title, url, thumb, dur, seen_at, state, job_id, asset_id FROM sub_items WHERE {cond} ORDER BY seen_at DESC, id ASC LIMIT ?1"))?;
            let part = st
                .query_map([limit], |r| {
                    Ok(I { id: r.get(0)?, sub: r.get(1)?, title: r.get(2)?, url: r.get(3)?, thumb: r.get(4)?, dur: r.get(5)?, at: r.get(6)?, state: r.get(7)?, job_id: r.get(8)?, asset_id: r.get(9)? })
                })?
                .collect::<rusqlite::Result<Vec<I>>>()?;
            items.extend(part);
        }
        items.sort_by(|a, b| b.at.cmp(&a.at).then(a.id.cmp(&b.id)));
        Ok(json!({"subs": subs, "items": items, "every": EVERY_HOURS}))
    })
}

/// 到期的订阅（上次查是 EVERY_HOURS 以前）
pub fn due(core: &Core) -> Result<Vec<i64>> {
    let before = now() - EVERY_HOURS * 3600 * 1000;
    core.lib.with_db(|db| {
        let mut st = db.prepare("SELECT id FROM subs WHERE last_check <= ?1 ORDER BY last_check ASC")?;
        let ids = st.query_map([before], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    })
}

/// 这次查出新东西、要告诉用户的订阅：只提醒的；自动下载的一次查出太多、没有自动下载的（held）
#[derive(Debug, Clone, Serialize)]
pub struct News {
    pub id: i64,
    pub title: String,
    pub n: usize,
    pub held: bool,
}

/// 查了一批的结果（「现在查一遍」查完给个交代）：查了几个、一共几个新的、几个没查成（和第一个没查成的原因）
#[derive(Debug, Clone, Default, Serialize)]
pub struct Checked {
    pub n: usize,
    pub fresh: usize,
    pub failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 查一批订阅（一个一个来，之间隔几秒，不一起打网站）。返回要告诉用户的和这一批的结果
pub async fn check_many(core: &Core, ids: &[i64]) -> (Vec<News>, Checked) {
    let mut news = vec![];
    let mut sum = Checked { n: ids.len(), ..Default::default() };
    for (k, id) in ids.iter().enumerate() {
        if k > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        }
        match check(core, *id).await {
            Ok((n, held)) => {
                sum.fresh += n;
                if n > 0 {
                    if let Ok(Some((title, mode))) = core.lib.with_db(|db| Ok(db.query_row("SELECT title, mode FROM subs WHERE id = ?1", [id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?)) {
                        if mode != "auto" || held {
                            news.push(News { id: *id, title, n, held });
                        }
                    }
                }
            }
            Err(e) => {
                sum.failed += 1;
                sum.error.get_or_insert_with(|| e.to_string());
            }
        }
    }
    (news, sum)
}

/// 查完告诉界面：侧栏的数字、只提醒的订阅出了新的弹提示条（`subs` 事件）
pub fn tell(core: &Core, news: Vec<News>) {
    core.emit(crate::model::Event::Subs { fresh: fresh_total(core), news });
}

/// 还没处理的新条目一共几个（侧栏的数字）
pub fn fresh_total(core: &Core) -> i64 {
    core.lib.with_db(|db| Ok(db.query_row("SELECT COUNT(*) FROM sub_items WHERE state = 'new'", [], |r| r.get(0))?)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(list_kind("https://www.youtube.com/@BlenderStudio"), "channel");
        assert_eq!(list_kind("https://www.youtube.com/channel/UCSMOQeBJ2RAnuFungnQOxLg/videos"), "channel");
        assert_eq!(list_kind("https://www.youtube.com/playlist?list=PL123"), "playlist");
        assert_eq!(list_kind("https://www.youtube.com/watch?v=abc&list=PL123"), "post");
        assert_eq!(list_kind("https://space.bilibili.com/1234567"), "channel");
        assert_eq!(list_kind("https://space.bilibili.com/1234567/channel/collectiondetail?sid=1"), "playlist");
        assert_eq!(list_kind("https://feeds.example.com/podcast.xml"), "podcast");
        assert_eq!(list_kind("https://x.com/a/status/1"), "post");
    }

    fn entry(id: &str) -> crate::model::Entry {
        crate::model::Entry { id: id.into(), title: format!("视频 {id}"), dur: Some(83.0), thumb: None, url: format!("https://www.youtube.com/watch?v={id}"), n: 1, item: None }
    }

    async fn core() -> (tempfile::TempDir, Core) {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        (dir, core)
    }

    /// 第一次订阅时已有的都算看过；以后读到的只有新的算新；同时查不重复；不要了、改回新的；取消订阅连条目一起删
    #[tokio::test]
    async fn first_seen_then_only_new() {
        let (_d, core) = core().await;
        let id = insert_sub(&core, "https://www.youtube.com/@Test", None, Some("测试频道".into()), &[entry("a"), entry("b")], "notify", "best").unwrap();
        let v = view(&core).unwrap();
        assert_eq!(v["subs"][0]["title"], "测试频道");
        assert_eq!(v["subs"][0]["fresh"], 0);
        assert_eq!(v["subs"][0]["kind"], "channel");
        assert_eq!(v["items"].as_array().unwrap().len(), 0, "订阅时已有的不列出来");
        // 再读一次：多了 c、d
        let n1 = insert_new(&core, id, &[entry("d"), entry("c"), entry("a"), entry("b")]).unwrap();
        assert_eq!(n1.len(), 2);
        // 同样的再读一次（两个同时查也一样）：没有新的
        assert!(insert_new(&core, id, &[entry("d"), entry("c")]).unwrap().is_empty());
        let v = view(&core).unwrap();
        assert_eq!(v["subs"][0]["fresh"], 2);
        assert_eq!(fresh_total(&core), 2);
        let items = v["items"].as_array().unwrap();
        assert_eq!(items.iter().map(|i| i["dur"].as_str().unwrap()).collect::<Vec<_>>(), ["1:23", "1:23"]);
        let first = items[0]["id"].as_i64().unwrap();
        item_act(&core, first, "skip").unwrap();
        assert_eq!(fresh_total(&core), 1);
        item_act(&core, first, "new").unwrap();
        assert_eq!(fresh_total(&core), 2);
        update(&core, id, Some("auto"), Some("mp3")).unwrap();
        let v = view(&core).unwrap();
        assert_eq!((v["subs"][0]["mode"].as_str(), v["subs"][0]["fmt"].as_str()), (Some("auto"), Some("mp3")));
        // 不认识的格式不存
        assert!(update(&core, id, None, Some("wav")).is_err());
        assert_eq!(view(&core).unwrap()["subs"][0]["fmt"], "mp3");
        remove(&core, id).unwrap();
        assert_eq!(view(&core).unwrap()["subs"].as_array().unwrap().len(), 0);
        assert_eq!(core.lib.with_db(|db| Ok(db.query_row("SELECT COUNT(*) FROM sub_items", [], |r| r.get::<_, i64>(0))?)).unwrap(), 0);
        // 编号不复用：删了的订阅、条目的编号不给新的（任务里存着条目编号）
        let id2 = insert_sub(&core, "https://www.youtube.com/@Test2", None, None, &[], "notify", "best").unwrap();
        assert!(id2 > id);
        let new2 = insert_new(&core, id2, &[entry("z")]).unwrap();
        assert!(new2[0] > first);
    }

    /// 同一个链接、同一个列表编号（换了个写法）再订阅：说「已经订阅过了」，不是数据库的原文
    #[tokio::test]
    async fn already_subscribed() {
        let (_d, core) = core().await;
        let key = list_key("https://www.youtube.com/@Test", Some("UC123"));
        assert_eq!(key.as_deref(), Some("youtube:UC123"));
        insert_sub(&core, "https://www.youtube.com/@Test", key.clone(), None, &[], "notify", "best").unwrap();
        let e = insert_sub(&core, "https://www.youtube.com/channel/UC123/videos", list_key("https://www.youtube.com/channel/UC123/videos", Some("UC123")), None, &[], "notify", "best").unwrap_err();
        assert_eq!(e.to_string(), tr!("已经订阅过了"));
        let e = insert_sub(&core, "https://www.youtube.com/@Test", None, None, &[], "notify", "best").unwrap_err();
        assert_eq!(e.to_string(), tr!("已经订阅过了"));
        // 读不到列表编号的不互相挡
        insert_sub(&core, "https://feeds.example.com/a.xml", None, None, &[], "notify", "best").unwrap();
        insert_sub(&core, "https://feeds.example.com/b.xml", None, None, &[], "notify", "best").unwrap();
    }

    /// 条目的键：播客用 guid（enclosure 地址整批换了也认得出），有自己编号的用编号，编号是按排第几补的用地址
    #[tokio::test]
    async fn item_keys() {
        let ep = |n: u32, host: &str, guid: &str| crate::model::Entry {
            id: n.to_string(),
            title: format!("第 {guid} 集"),
            dur: None,
            thumb: None,
            url: format!("https://{host}/{guid}.mp3#__youtubedl_smuggle=%7B%22force_videoid%22%3A+%22{guid}%22%7D"),
            n,
            item: None,
        };
        assert_eq!(entry_key(&ep(1, "cdn.a.com", "ep2")), "guid:ep2");
        assert_eq!(entry_key(&entry("dQw4w9WgXcQ")), "id:dQw4w9WgXcQ");
        let mut pos = entry("x");
        pos.id = "3".into();
        pos.n = 3;
        assert_eq!(entry_key(&pos), pos.url);
        let (_d, core) = core().await;
        let id = insert_sub(&core, "https://feeds.example.com/p.xml", None, None, &[ep(1, "cdn.a.com", "ep2"), ep(2, "cdn.a.com", "ep1")], "notify", "best").unwrap();
        // 第三集出来了、播客同时换了托管（地址全变了）：只有第三集是新的
        let n = insert_new(&core, id, &[ep(1, "cdn.b.com", "ep3"), ep(2, "cdn.b.com", "ep2"), ep(3, "cdn.b.com", "ep1")]).unwrap();
        assert_eq!(n.len(), 1);
        assert_eq!(view(&core).unwrap()["items"][0]["title"], "第 ep3 集");
    }

    /// 平铺列表里没有编号的条目：Captae 用的是排第几，出了新的会错位；按地址认才对
    #[tokio::test]
    async fn positional_ids_keyed_by_url() {
        let (_d, core) = core().await;
        let pos = |v: &str, n: u32| {
            let mut e = entry(v);
            e.id = n.to_string();
            e.n = n;
            e
        };
        let id = insert_sub(&core, "https://feeds.example.com/p.xml", None, None, &[pos("ep2", 1), pos("ep1", 2)], "notify", "best").unwrap();
        let n = insert_new(&core, id, &[pos("ep3", 1), pos("ep2", 2), pos("ep1", 3)]).unwrap();
        assert_eq!(n.len(), 1);
        assert_eq!(view(&core).unwrap()["items"][0]["title"], "视频 ep3");
    }

    fn state(core: &Core, item: i64) -> (String, Option<i64>, Option<i64>) {
        core.lib.with_db(|db| Ok(db.query_row("SELECT state, job_id, asset_id FROM sub_items WHERE id = ?1", [item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)).unwrap()
    }

    /// 加进下载：任务带着条目编号，双击也只加一个；任务结束按条目编号回写（任务编号每次打开都重新排）；
    /// 没下完就取消：改回新的；打开 Captae 时对账
    #[tokio::test]
    async fn download_and_write_back() {
        let (_d, core) = core().await;
        core.patch_settings(&serde_json::json!({"ytdlpPath": "/nonexistent/captae-test/yt-dlp"})).unwrap();
        let id = insert_sub(&core, "https://www.youtube.com/@Test", None, None, &[], "notify", "mp3").unwrap();
        let ids = insert_new(&core, id, &[entry("x"), entry("y")]).unwrap();
        let (a, b) = (ids[0], ids[1]);
        item_act(&core, a, "download").unwrap();
        item_act(&core, a, "download").unwrap();
        let jobs: Vec<_> = core.jobs().into_iter().filter(|j| j.req.sub_item == Some(a)).collect();
        assert_eq!(jobs.len(), 1, "双击只加一个");
        let j = &jobs[0];
        assert_eq!((j.req.format.as_deref(), j.req.audio_only, j.req.origin.as_deref()), (Some("MP3"), true, Some("subs")));
        assert_eq!(state(&core, a), ("queued".into(), Some(j.id as i64), None));
        // 下完：done + 素材编号；之后同一条的失败不改回去
        on_job_end(&core, a, Some(77), true);
        assert_eq!(state(&core, a), ("done".into(), Some(j.id as i64), Some(77)));
        on_job_end(&core, a, None, false);
        assert_eq!(state(&core, a).0, "done");
        // 另一条：加进下载后取消，改回新的，能再下
        item_act(&core, b, "download").unwrap();
        let jb = core.jobs().into_iter().find(|j| j.req.sub_item == Some(b)).unwrap();
        core.act(jb.id, crate::model::JobAction::Cancel).unwrap();
        assert_eq!(state(&core, b), ("new".into(), None, None));
        // 对账：queued 但队列里没有它的任务 → 新的；有任务的记成这次的任务编号
        core.lib.with_db(|db| Ok(db.execute("UPDATE sub_items SET state = 'queued', job_id = 999 WHERE id = ?1", [b])?)).unwrap();
        core.lib.with_db(|db| Ok(db.execute("UPDATE sub_items SET job_id = 998 WHERE id = ?1", [a])?)).unwrap();
        reconcile(&core);
        assert_eq!(state(&core, b), ("new".into(), None, None));
        assert_eq!(state(&core, a), ("done".into(), Some(j.id as i64), Some(77)));
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_req("best"), (None, Some("MP4".into()), false));
        assert_eq!(fmt_req("mp3"), (None, Some("MP3".into()), true));
        assert_eq!(fmt_req("1080p").0.as_deref(), Some("1080p"));
        assert!(FMTS.iter().all(|f| check_fmt(f).is_ok()));
        assert!(check_fmt("wav").is_err());
    }

    #[test]
    fn fetch_error_formatting() {
        use crate::errors::{ErrorCode, Failure};
        let login = Failure::new(ErrorCode::NeedLogin, "这个视频要登录 YouTube 才能看", "");
        let msg = format_fetch_error(&login);
        assert!(msg.starts_with("这个视频要登录 YouTube 才能看") && msg.contains("设置") && msg.contains("也读取浏览器里的登录状态"), "{msg}");

        let risk = Failure::new(ErrorCode::NeedLogin, "哔哩哔哩限制了未登录访问", "").with_reason("bilibili_risk");
        assert_eq!(format_fetch_error(&risk), "哔哩哔哩限制了未登录访问");

        let net = Failure::new(ErrorCode::Network, "连接超时", "");
        assert_eq!(format_fetch_error(&net), "连接超时");
    }

    #[test]
    fn fetch_limit_matches_list_kind() {
        assert_eq!(fetch_limit("https://space.bilibili.com/946974"), Some(SUB_RECENT_ENTRIES));
        assert_eq!(fetch_limit("https://space.bilibili.com/946974/video"), Some(SUB_RECENT_ENTRIES));
        assert_eq!(fetch_limit("https://www.youtube.com/@BlenderStudio"), Some(SUB_RECENT_ENTRIES));
        assert_eq!(fetch_limit("https://feeds.example.com/podcast.xml"), Some(SUB_RECENT_ENTRIES));
        assert_eq!(fetch_limit("https://space.bilibili.com/2142762/lists/3662502?type=season"), None);
        assert_eq!(fetch_limit("https://space.bilibili.com/2142762/channel/collectiondetail?sid=57445"), None);
        assert_eq!(fetch_limit("https://space.bilibili.com/84912/favlist?fid=1103407912"), None);
        assert_eq!(fetch_limit("https://www.youtube.com/playlist?list=PL123"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn add_bilibili_space_limits_entries_and_aborts_on_error() {
        let (d, core) = core().await;
        let fake = d.path().join("yt-dlp");
        let log = d.path().join("args.txt");
        let json = r#"{"_type":"playlist","id":"946974","title":"测试 UP 主","entries":[{"_type":"url","id":"BV1a","title":"视频1","url":"https://www.bilibili.com/video/BV1a"},{"_type":"url","id":"BV1b","title":"视频2","url":"https://www.bilibili.com/video/BV1b"}]}"#;
        let script = format!("#!/bin/sh\necho \"$*\" > '{l}'\necho '{j}'\n", l = log.display(), j = json);
        crate::tools::testkit::write_script(&fake, &script);
        core.patch_settings(&json!({"ytdlpPath": fake.display().to_string(), "proxyMode": "none", "autoUpdate": false, "cookiesFromBrowser": ""})).unwrap();

        let id = add(&core, "https://space.bilibili.com/946974", "notify", "best").await.unwrap();
        let got = std::fs::read_to_string(&log).unwrap();
        assert!(got.contains("--flat-playlist") && got.contains("--abort-on-error") && got.contains("--playlist-end 30"), "{got}");
        let v = view(&core).unwrap();
        assert_eq!(v["subs"][0]["id"], id);
        assert_eq!(v["subs"][0]["title"], "测试 UP 主");
    }
}
