//! 直播间（2026-12-30，群里要的：主播开播了自动录，不用守着）。直播间是订阅的一种（`subs.kind = 'live'`），表、订阅页、任务回写都和 subs.rs 共用。
//!
//! - 认得抖音（`sites/douyin/live.rs`）和哔哩哔哩（`sites/bilibili.rs`）的直播间，都不用登录就能查有没有开播。
//! - 每个直播间一分钟查一次（[`EVERY_MS`]），一个一个来；连着没查成的越隔越久，最长半小时。
//! - 每一场直播有自己的编号（抖音是 `id_str`，B 站是开播时间），记成一条 `sub_items`（键 `live:<这一场>`）：同一场只提醒一次、只录一份。
//! - 「自动录」的：开播就加一个录直播的任务，马上开始，不占「同时下几个」的名额。录着录着断了（网络、主播重连、Captae 重开过）而这一场还没完，
//!   再录一段（键后面加 `#2`、`#3`……）。人点了「停止并保存」、取消了的，这一场就不再录。
//! - 没录成、或者一段不到一分钟就断了：隔 2、4、8……最长 10 分钟再试，不会一分钟冒一个失败的任务。
//! - 下播：连着两次查到没在播才算（主播断线重连时会闪一下）。还在录的停下来保存；直播流两分钟没有新内容的也停下来，接着录下一段。

use crate::errors::{ErrorCode, Failure, Known};
use crate::model::{Job, JobAction, JobId};
use crate::queue::Core;
use crate::sites::{bilibili, douyin};
use crate::{subs, tr};
use anyhow::{anyhow, bail, Result};
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// 一个直播间多久查一次
pub const EVERY_MS: i64 = 60_000;
/// 连着没查成时最长隔多久
const EVERY_MAX_MS: i64 = 30 * 60_000;
/// 没录成时最长隔多久再试
const RETRY_MAX_MS: i64 = 10 * 60_000;
/// 短于这么多秒就断了的，和没录成一样隔一会儿再试
const SHORT_SECS: f64 = 60.0;
/// 直播流多久没有新内容算卡住了
const STALL_MS: i64 = 120_000;

/// 调试版的测试开关：`CAPTAE_TEST_LIVE_ORIGIN=http://127.0.0.1:端口` 时查直播间的请求都发到本机的测试服务。
/// 正式版编译不进去（和 `CAPTAE_TEST_DOUYIN_ORIGIN` 一样）
#[cfg(debug_assertions)]
pub fn test_origin() -> Option<String> {
    #[cfg(test)]
    if let Some(o) = tests::ORIGIN.get() {
        return Some(o.clone());
    }
    std::env::var("CAPTAE_TEST_LIVE_ORIGIN").ok().filter(|o| o.starts_with("http://127.0.0.1:"))
}
#[cfg(not(debug_assertions))]
pub fn test_origin() -> Option<String> {
    None
}

/// 录下来的文件叫什么：「主播 - 直播间标题」。标题里已经有主播名字的不重复写
pub fn name_title(name: &str, title: &str) -> String {
    let (name, title) = (name.trim(), title.trim());
    if title.is_empty() || name.is_empty() || title.starts_with(name) {
        return if title.is_empty() { name } else { title }.to_string();
    }
    format!("{name} - {title}")
}

/// 直播间链接现在没在播：告诉用户可以订阅，开播了自动录
pub fn not_live(site: &str, name: &str, avatar: Option<String>, raw: String) -> Failure {
    let mut f = Failure::new(ErrorCode::LiveUpcoming, tr!("{name}现在没在直播。订阅这个直播间，开播了会自动录", name = name), raw);
    f.site = Some(site.into());
    f.known = Some(Known { title: Some(name.into()), uploader: Some(name.into()), thumbnail: avatar, duration: None });
    f
}

/// 一个直播间
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Room {
    Douyin(String),
    Bilibili(String),
}

/// 正在播的这一场
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub cover: Option<String>,
}

/// 链接是哪个直播间（只看链接本身，不联网）
pub fn room_of(url: &str) -> Option<Room> {
    douyin::live::rid(url).map(Room::Douyin).or_else(|| bilibili::room_id(url).map(Room::Bilibili))
}

impl Room {
    pub fn url(&self) -> String {
        match self {
            Room::Douyin(id) => douyin::live::room_url(id),
            Room::Bilibili(id) => format!("https://live.bilibili.com/{id}"),
        }
    }

    /// 查一次：正在播的这一场，没在播是 None
    async fn look(&self, http: &reqwest::Client) -> Result<Option<Session>, Failure> {
        Ok(match self {
            Room::Douyin(id) => douyin::live::room(http, id).await?.live.map(|l| Session { id: l.id, title: l.title, cover: l.cover }),
            Room::Bilibili(id) => {
                let r = bilibili::room(http, id).await?;
                r.since.map(|t| Session { id: t, title: r.title, cover: r.cover })
            }
        })
    }

    /// 订阅时读一次：理顺了的直播间（B 站的短号换成长号）、主播的名字和头像
    async fn who(&self, http: &reqwest::Client) -> Result<(Room, String, Option<String>), Failure> {
        Ok(match self {
            Room::Douyin(id) => {
                let r = douyin::live::room(http, id).await?;
                (self.clone(), r.name, r.avatar)
            }
            Room::Bilibili(id) => {
                let r = bilibili::room(http, id).await?;
                let (name, face) = bilibili::anchor(http, r.uid).await?;
                (Room::Bilibili(r.id), name, face)
            }
        })
    }
}

/// 可能是直播间：直播间的链接，或者要联网才知道的（分享短链、抖音个人主页）
fn maybe(url: &str) -> bool {
    let short = url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| matches!(h, "v.douyin.com" | "b23.tv"))).unwrap_or(false);
    short || room_of(url).is_some() || douyin::live::user_of(url).is_some()
}

/// 订阅页填进来的链接：是直播间就订阅，返回订阅编号；不是直播间返回 None，照旧当频道、播放列表处理
pub async fn add(core: &Core, url: &str, mode: &str, fmt: &str) -> Result<Option<i64>> {
    if !maybe(url) {
        return Ok(None);
    }
    crate::net::guard_url(&core.toolbox(), url).await.map_err(|e| anyhow!(crate::errors::from_anyhow(&e, url).message))?;
    let http = core.http();
    let mut url = url.to_string();
    if room_of(&url).is_none() && douyin::live::user_of(&url).is_none() {
        let r = http.get(&url).timeout(Duration::from_secs(20)).send().await.map_err(|e| anyhow!(crate::errors::from_anyhow(&anyhow::Error::new(e), &url).message))?;
        url = r.url().to_string();
    }
    let room = match (room_of(&url), douyin::live::user_of(&url)) {
        (Some(r), _) => r,
        (None, Some(u)) => match douyin::live::rid_of_user(&http, &u).await.map_err(|f| anyhow!(f.message))? {
            Some(r) => Room::Douyin(r),
            None => bail!(tr!("这个抖音账号现在没在直播，从分享链接和主页认不出直播间。填直播间的链接（live.douyin.com/数字），或者等开播了再填")),
        },
        _ => return Ok(None),
    };
    let (room, name, face) = room.who(&http).await.map_err(|f| anyhow!(f.message))?;
    let id = subs::insert_room(core, &room.url(), &name, face.as_deref(), mode, fmt)?;
    // 正在播的话马上就能看到、录起来，不用等下一分钟
    if let Err(e) = subs::check(core, id).await {
        tracing::info!("直播间 {id} 刚订阅时没查成：{e:#}");
    }
    Ok(Some(id))
}

/// 直播间上次看到的样子（`Core.live`，只在内存里，每次打开 Captae 重新算）
#[derive(Default)]
pub struct State {
    /// 正在播、但查到没在播几次了。没有的：这次打开 Captae 以后还没查到在播过
    misses: Mutex<HashMap<i64, u32>>,
    /// 正在录的任务上次看到时录了多少、什么时候开始没变的
    growth: Mutex<HashMap<JobId, (f64, i64)>>,
}

struct Item {
    id: i64,
    key: String,
    state: String,
    stopped: bool,
    tries: i64,
    retry_at: i64,
}

/// 这一场最近的一条
fn last_item(core: &Core, sub: i64, session: &str) -> Result<Option<Item>> {
    let key = format!("live:{session}");
    core.lib.with_db(|db| {
        Ok(db
            .query_row(
                "SELECT id, item_key, state, stopped, tries, retry_at FROM sub_items WHERE sub_id = ?1 AND (item_key = ?2 OR item_key LIKE ?2 || '#%') ORDER BY id DESC LIMIT 1",
                params![sub, key],
                |r| Ok(Item { id: r.get(0)?, key: r.get(1)?, state: r.get(2)?, stopped: r.get(3)?, tries: r.get(4)?, retry_at: r.get(5)? }),
            )
            .optional()?)
    })
}

/// 给这一场加一条：第一次是 `live:<这一场>`，再录一段是 `…#2`、`…#3`
fn insert(core: &Core, sub: i64, url: &str, s: &Session, after: Option<&Item>) -> Result<i64> {
    let key = match after {
        None => format!("live:{}", s.id),
        Some(i) => {
            let n = i.key.rsplit_once('#').and_then(|(_, n)| n.parse::<u32>().ok()).unwrap_or(1);
            format!("live:{}#{}", s.id, n + 1)
        }
    };
    core.lib.with_db(|db| {
        db.execute(
            "INSERT INTO sub_items (sub_id, item_key, url, title, thumb, seen_at, state, tries) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'new', ?7)",
            params![sub, key, url, if s.title.is_empty() { tr!("直播") } else { s.title.clone() }, s.cover, crate::util::now_ms(), after.map_or(0, |i| i.tries)],
        )?;
        Ok(db.last_insert_rowid())
    })
}

/// 这个直播间有没有别的任务在录（用户自己在下载页点的）：两个一起录会用同一个中间目录
fn recorded_by_hand(core: &Core, url: &str) -> bool {
    core.jobs().iter().any(|j| j.req.record_live && j.req.sub_item.is_none() && j.state.is_active() && room_of(&j.url).is_some_and(|r| r.url() == url))
}

/// 查一个直播间，开播了的按订阅的设置录起来。返回是不是刚开播（这一场第一次看到，要告诉用户）。
/// 调用方已经占住了这个订阅（subs::check）
pub async fn check(core: &Core, id: i64) -> Result<bool> {
    let row = core.lib.with_db(|db| {
        Ok(db.query_row("SELECT url, mode, fmt, live_now, error FROM subs WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?))
        })
        .optional()?)
    })?;
    let Some((url, mode, fmt, was, had_error)) = row else { return Ok(false) };
    let room = room_of(&url).ok_or_else(|| anyhow!("not a live room: {url}"))?;
    let now = match room.look(&core.http()).await {
        Ok(s) => s,
        Err(f) => {
            let shown = subs::note_failed(core, id, &f.message)?;
            tracing::info!("直播间 {id} 没查成：{} {}", f.message, f.raw);
            if shown && had_error.is_none() {
                subs::tell(core, vec![]);
            }
            return Err(anyhow::Error::new(f));
        }
    };
    core.lib.with_db(|db| Ok(db.execute("UPDATE subs SET last_check = ?2, fails = 0, error = NULL WHERE id = ?1", params![id, crate::util::now_ms()])?))?;
    // 订阅页要更新：开播、下播、又录了一段、又查得了了
    let tell = |yes: bool| {
        if yes {
            subs::tell(core, vec![]);
        }
    };
    let mut changed = had_error.is_some();
    let Some(s) = now else {
        if was.is_some() && went_off(core, id) {
            off(core, id)?;
            changed = true;
        }
        tell(changed);
        return Ok(false);
    };
    core.live.misses.lock().unwrap().insert(id, 0);
    if was.as_deref() != Some(s.id.as_str()) {
        // 换了一场：上一场没录的不能再录了
        if was.is_some() {
            off(core, id)?;
        }
        core.lib.with_db(|db| Ok(db.execute("UPDATE subs SET live_now = ?2 WHERE id = ?1", params![id, s.id])?))?;
        changed = true;
    }
    let auto = mode == "auto";
    if auto && recorded_by_hand(core, &url) {
        tell(changed);
        return Ok(false);
    }
    let mut started = false;
    let item = match last_item(core, id, &s.id)? {
        None => {
            started = true;
            Some(insert(core, id, &url, &s, None)?)
        }
        // 人停过的，这一场不再录；没录成的还没到再试的时候
        Some(i) if i.stopped || i.retry_at > crate::util::now_ms() => None,
        Some(i) => match i.state.as_str() {
            "done" => Some(insert(core, id, &url, &s, Some(&i))?),
            "failed" => {
                drop_failed(core, i.id);
                Some(i.id)
            }
            // 开播以后才从「只提醒」改成「自动录」，或者上一场还在保存、等着录这一场
            "new" => Some(i.id),
            _ => None,
        },
    };
    // 「只提醒」的，人点了「从现在开始录」以后断了也接着录；还没点的（new）不动。
    // 上一场的还在保存：等它存完，下次查到再录（同一个直播间的两个任务会用同一个中间目录）
    if let Some(i) = item {
        let asked = auto || core.lib.with_db(|db| Ok(db.query_row("SELECT item_key LIKE '%#%' OR state = 'failed' FROM sub_items WHERE id = ?1", [i], |r| r.get::<_, bool>(0))?))?;
        if asked && !busy(core, id) {
            subs::download(core, i, &fmt)?;
        }
        changed = true;
    }
    tell(changed);
    Ok(started)
}

/// 查到没在播：是不是真的下播了。连着两次才算；这次打开 Captae 以后第一次查就没在播的，马上算
fn went_off(core: &Core, id: i64) -> bool {
    let mut m = core.live.misses.lock().unwrap();
    match m.get_mut(&id) {
        Some(n) if *n == 0 => {
            *n = 1;
            false
        }
        _ => {
            m.remove(&id);
            true
        }
    }
}

/// 下播了：没录的那一条改成 over，还在录的停下来保存
fn off(core: &Core, id: i64) -> Result<()> {
    core.lib.with_db(|db| {
        db.execute("UPDATE sub_items SET state = 'over' WHERE sub_id = ?1 AND state = 'new'", [id])?;
        db.execute("UPDATE subs SET live_now = NULL WHERE id = ?1", [id])?;
        Ok(())
    })?;
    for j in recordings(core, id) {
        core.stop_stalled(j.id);
    }
    Ok(())
}

/// 这个订阅的任务
fn jobs_of(core: &Core, sub: i64) -> impl Iterator<Item = Job> + '_ {
    let of = move |item: i64| core.lib.with_db(|db| Ok(db.query_row("SELECT sub_id FROM sub_items WHERE id = ?1", [item], |r| r.get::<_, i64>(0)).optional()?)).ok().flatten();
    core.jobs().into_iter().filter(move |j| j.req.sub_item.and_then(of) == Some(sub))
}

/// 这个订阅正在录的任务
fn recordings(core: &Core, sub: i64) -> Vec<Job> {
    jobs_of(core, sub).filter(|j| j.recording()).collect()
}

/// 这个订阅还有没结束的任务（在录、在保存）
fn busy(core: &Core, sub: i64) -> bool {
    jobs_of(core, sub).any(|j| j.state.is_active())
}

/// 录着的任务两分钟没有新内容（网断了 ffmpeg 还挂着等）：停下来保存，下次查到还在播就接着录
/// 每次看有没有到点的都查一遍，不跟着查直播间走：网断了，直播间也查不成
fn stop_stalled(core: &Core) {
    let now = crate::util::now_ms();
    let jobs: Vec<Job> = core.jobs().into_iter().filter(|j| j.req.sub_item.is_some() && j.recording()).collect();
    let mut g = core.live.growth.lock().unwrap();
    let mut stuck = vec![];
    for j in &jobs {
        let e = g.entry(j.id).or_insert((j.got, now));
        if e.0 != j.got {
            *e = (j.got, now);
        } else if now - e.1 >= STALL_MS {
            g.remove(&j.id);
            stuck.push(j.id);
        }
    }
    drop(g);
    for id in stuck {
        tracing::info!("直播任务 {id} 两分钟没有新内容，停下来保存");
        core.stop_stalled(id);
    }
}

/// 再试之前，把上次没录成的那个任务从下载列表里拿掉（不然一场直播能攒下几十条失败）
fn drop_failed(core: &Core, item: i64) {
    for j in core.jobs() {
        if j.req.sub_item == Some(item) && j.state == crate::model::JobState::Failed {
            let _ = core.act(j.id, JobAction::Remove);
        }
    }
}

/// 录直播间的任务结束了：是不是人停的、录了多久；没录成的定好什么时候再试（之后 subs::on_job_end 再改状态）
pub fn on_job_end(core: &Core, item: i64, j: &Job) {
    core.live.growth.lock().unwrap().remove(&j.id);
    let rec = j.rec.clone().unwrap_or_default();
    let ok = j.state == crate::model::JobState::Done;
    let good = ok && rec.secs.unwrap_or(0.0) >= SHORT_SECS;
    let r = core.lib.with_db(|db| {
        let tries: i64 = db.query_row("SELECT tries FROM sub_items WHERE id = ?1", [item], |r| r.get(0)).optional()?.unwrap_or(0);
        let tries = if good { 0 } else { tries + 1 };
        let wait = if good { 0 } else { (EVERY_MS << tries.min(8)).min(RETRY_MAX_MS) };
        db.execute(
            "UPDATE sub_items SET stopped = MAX(stopped, ?2), tries = ?3, retry_at = ?4, dur = COALESCE(?5, dur) WHERE id = ?1",
            params![item, rec.by_user, tries, crate::util::now_ms() + wait, rec.secs.filter(|_| ok).map(crate::util::clock)],
        )?;
        Ok(())
    });
    if let Err(e) = r {
        tracing::warn!("直播间的这一段没回写（条目 {item}）：{e:#}");
    }
}

/// 这一条是哪一场的，那一场现在还在播（订阅页点「从现在开始录」「接着录」时看）
pub fn on_air(core: &Core, item: i64) -> Result<bool> {
    core.lib.with_db(|db| {
        let r = db.query_row("SELECT s.live_now, i.item_key FROM sub_items i JOIN subs s ON s.id = i.sub_id WHERE i.id = ?1", [item], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))).optional()?;
        Ok(r.is_some_and(|(now, key)| now.is_some_and(|n| key == format!("live:{n}") || key.starts_with(&format!("live:{n}#")))))
    })
}

/// 停了以后又想录：这一场再加一段，返回新条目
pub fn again(core: &Core, item: i64) -> Result<i64> {
    let (sub, url, title, cover, session) = core.lib.with_db(|db| {
        Ok(db.query_row("SELECT s.id, s.url, i.title, i.thumb, s.live_now FROM sub_items i JOIN subs s ON s.id = i.sub_id WHERE i.id = ?1", [item], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?))
        })?)
    })?;
    let Some(session) = session.filter(|_| on_air(core, item).unwrap_or(false)) else { bail!(tr!("这场直播已经结束了")) };
    let last = last_item(core, sub, &session)?;
    if last.as_ref().is_some_and(|l| matches!(l.state.as_str(), "queued" | "new")) {
        bail!(tr!("这场直播已经在录了"));
    }
    insert(core, sub, &url, &Session { id: session, title, cover }, last.as_ref())
}

/// 到点该查的直播间：一分钟一次，连着没查成的翻倍，最长半小时。正在播的最长两分钟：断网录到一半停了，网好了要马上接着录
pub fn due(core: &Core) -> Result<Vec<i64>> {
    let now = crate::util::now_ms();
    core.lib.with_db(|db| {
        let mut st = db.prepare("SELECT id, last_check, CASE WHEN live_now IS NULL THEN fails ELSE MIN(fails, 1) END FROM subs WHERE kind = 'live' ORDER BY last_check ASC")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().filter(|(_, at, fails)| now - at >= (EVERY_MS << (*fails).clamp(0, 8)).min(EVERY_MAX_MS)).map(|r| r.0).collect())
    })
}

/// 看一遍到点的直播间。回查了几个
pub async fn check_due(core: &Core) -> usize {
    stop_stalled(core);
    let Ok(ids) = due(core) else { return 0 };
    for (k, id) in ids.iter().enumerate() {
        if k > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let (news, _) = subs::check_many(core, &[*id]).await;
        if !news.is_empty() {
            subs::tell(core, news);
        }
        // 断网时一个要等二十秒才算没查成，直播间多的话一遍要好几分钟
        stop_stalled(core);
    }
    ids.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::sync::OnceLock;

    pub(super) static ORIGIN: OnceLock<String> = OnceLock::new();
    /// 假的直播间：房间号 → 这一场的编号（None 没在播）。没列的房间号回一个读不懂的
    static ROOMS: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

    fn set(room: &str, session: Option<&str>) {
        ROOMS.lock().unwrap().get_or_insert_with(HashMap::new).insert(room.into(), session.map(str::to_string));
    }

    /// 假的抖音、B 站直播接口，整个测试进程共用一个（查直播间的地址是进程里的一个静态值）
    fn serve() {
        use std::io::{Read, Write};
        ORIGIN.get_or_init(|| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    std::thread::spawn(move || {
                        let mut b = vec![0u8; 16384];
                        let n = c.read(&mut b).unwrap_or(0);
                        let head = String::from_utf8_lossy(&b[..n]).to_string();
                        let path = head.split_whitespace().nth(1).unwrap_or_default().to_string();
                        let q: HashMap<String, String> = url::Url::parse(&format!("http://x{path}")).unwrap().query_pairs().into_owned().collect();
                        let find = |k: &str| ROOMS.lock().unwrap().as_ref().and_then(|m| m.get(q.get(k)?).cloned());
                        let v: Value = if path.contains("/room/web/enter/") {
                            find("web_rid").map_or(json!({"status_code": 4001038, "data": {}}), |s| douyin::live::tests::reply(s.as_deref(), "https://example.invalid/live"))
                        } else if path.contains("/reflow/info/") {
                            if q.get("sec_user_id").is_some_and(|u| u == "MS4wOn") { json!({"data": {"room": {"owner": {"web_rid": "70000001"}}}}) } else { json!({"status_code": 10011}) }
                        } else if path.contains("get_info") {
                            find("room_id").map_or(json!({"code": 1}), |s| json!({"code": 0, "data": {"room_id": 7734200, "uid": 1, "title": "打游戏", "live_status": i32::from(s.is_some()), "live_time": s.unwrap_or_default()}}))
                        } else {
                            json!({"code": 0, "data": {"info": {"uname": "某主播", "face": ""}}})
                        };
                        // 抖音 App 分享出来的短链
                        if path.starts_with("/share-") {
                            let to = if path == "/share-live" { "webcast.amemv.com/douyin/webcast/reflow/1?sec_user_id=MS4wOn" } else { "www.douyin.com/video/7693510493986868901" };
                            let port = c.local_addr().unwrap().port();
                            let _ = write!(c, "HTTP/1.1 302 Found\r\nLocation: http://{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", to.replacen(".com/", &format!(".com:{port}/"), 1));
                            return;
                        }
                        let body = if head.starts_with("HEAD") { String::new() } else { v.to_string() };
                        let _ = write!(c, "HTTP/1.1 200 OK\r\nSet-Cookie: ttwid=abc; path=/\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    });
                }
            });
            at
        });
    }

    /// 假的 yt-dlp：一直录，收到 SIGINT 整理好给出文件。`die` 那个文件在的话马上失败，`end` 在的话自己录完，`hang` 在的话没有新内容
    async fn core() -> (tempfile::TempDir, Core) {
        serve();
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let fake = dir.path().join("yt-dlp");
        let d = dir.path().display();
        #[cfg(unix)]
        crate::tools::testkit::write_script(
            &fake,
            &format!(
                "#!/bin/sh\nhome=\"\"; tmp=\"\"; prev=\"\"\nfor a; do\n  if [ \"$prev\" = \"-P\" ]; then case \"$a\" in temp:*) tmp=\"${{a#temp:}}\";; *) home=\"$a\";; esac; fi\n  prev=\"$a\"\ndone\n[ -e '{d}/die' ] && {{ echo 'ERROR: HTTP Error 404' >&2; exit 1; }}\nmkdir -p \"$tmp\" \"$home\"\nfin() {{ f=\"$home/live-$$.mp4\"; mv \"$tmp/live.mp4.part\" \"$f\"; echo \"CAPTAE|F|$f\"; exit 0; }}\ntrap fin INT\nwhile :; do [ -e '{d}/hang' ] || printf '0123456789abcdef' >> \"$tmp/live.mp4.part\"; [ -e '{d}/end' ] && {{ rm '{d}/end'; fin; }}; sleep 0.1; done\n"
            ),
        );
        core.patch_settings(&json!({"ytdlpPath": fake, "ffmpegPath": "/nonexistent/captae-test/ffmpeg", "proxyMode": "none", "ytdlpUseAria2": false, "maxConcurrent": 1})).unwrap();
        (dir, core)
    }

    async fn until<F: Fn() -> bool>(what: &str, core: &Core, f: F) {
        for _ in 0..400 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("等不到：{what}\n{:#}\n{:?}", subs::view(core).unwrap(), core.jobs().iter().map(|j| (j.state, j.fail.clone(), j.log.clone())).collect::<Vec<_>>());
    }

    /// 这个直播间的各条：（键，状态），从旧到新
    fn items(core: &Core, sub: i64) -> Vec<(String, String)> {
        core.lib
            .with_db(|db| {
                let mut st = db.prepare("SELECT item_key, state FROM sub_items WHERE sub_id = ?1 ORDER BY id")?;
                let v = st.query_map([sub], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(v)
            })
            .unwrap()
    }

    fn is(core: &Core, sub: i64, want: &[(&str, &str)]) -> bool {
        items(core, sub).iter().map(|(a, b)| (a.as_str(), b.as_str())).eq(want.iter().copied())
    }

    fn ready(core: &Core, sub: i64) {
        core.lib.with_db(|db| Ok(db.execute("UPDATE sub_items SET retry_at = 0 WHERE sub_id = ?1", [sub])?)).unwrap();
    }

    #[test]
    fn links() {
        assert_eq!(room_of("https://live.douyin.com/80017709309?a=1").unwrap().url(), "https://live.douyin.com/80017709309");
        assert_eq!(room_of("https://live.bilibili.com/h5/6").unwrap().url(), "https://live.bilibili.com/6");
        assert!(room_of("https://www.douyin.com/video/7").is_none() && !maybe("https://space.bilibili.com/1") && maybe("https://v.douyin.com/abc/"));
        assert_eq!(subs::list_kind("https://live.bilibili.com/6"), "live");
        assert_eq!(name_title("东方甄选", "美好生活"), "东方甄选 - 美好生活");
        assert_eq!((name_title("东方甄选", "东方甄选的直播"), name_title("甲", "")), ("东方甄选的直播".to_string(), "甲".to_string()));
    }

    /// 分享短链落到直播间：没有取抖音视频详情的办法（没装 deno、没配浏览器）也读得了；落到视频的照旧不归这里
    #[tokio::test]
    async fn short_link_without_video_reader() {
        use crate::sites::Site;
        serve();
        set("70000001", Some("a"));
        let port = url::Url::parse(ORIGIN.get().unwrap()).unwrap().port().unwrap();
        let mut b = reqwest::Client::builder().no_proxy();
        for h in ["v.douyin.com", "www.douyin.com", "webcast.amemv.com"] {
            b = b.resolve(h, ([127, 0, 0, 1], port).into());
        }
        let http = b.build().unwrap();
        let tools = crate::tools::Toolbox::default().with_runner(std::sync::Arc::new(crate::tools::InProcessRunner));
        let note = |_: String| {};
        let req = crate::engine::ytdlp::ProbeReq { url: "", headers: &Default::default(), item: None, record_live: true, note: &note, auth: None, extra: vec![] };
        let cx = crate::sites::Cx { tools: &tools, http: &http, req: &req };
        let live = format!("http://v.douyin.com:{port}/share-live");
        assert!(douyin::Douyin.matches(&live) && douyin::Douyin.ready(&tools));
        let Some(Ok(crate::engine::ytdlp::Probed::Video { info, .. })) = douyin::Douyin.probe(&cx, &live).await else { panic!("没读成") };
        assert_eq!(info.webpage_url.as_deref(), Some("https://live.douyin.com/70000001"));
        assert!(douyin::Douyin.probe(&cx, &format!("http://v.douyin.com:{port}/share-video")).await.is_none());
        assert!(douyin::Douyin.probe(&cx, "https://www.douyin.com/video/7693510493986868901").await.is_none());
    }

    /// 自动录：开播就录（别的下载占满了也录），断了接着录下一段，下播两次才算、停下来保存；换一场重新录
    #[cfg(unix)]
    #[tokio::test]
    async fn records_from_start_to_end() {
        let (dir, core) = core().await;
        set("80000001", None);
        let sub = subs::insert_room(&core, "https://live.douyin.com/80000001", "东方甄选", None, "auto", "best").unwrap();
        assert!(subs::insert_room(&core, "https://live.douyin.com/80000001", "东方甄选", None, "auto", "best").is_err(), "订阅过了");
        assert!(!check(&core, sub).await.unwrap() && items(&core, sub).is_empty());
        set("80000001", Some("s1"));
        assert!(check(&core, sub).await.unwrap(), "刚开播");
        assert!(!check(&core, sub).await.unwrap(), "同一场只说一次");
        until("在录", &core, || core.jobs().iter().any(|j| j.recording() && j.got > 0.0)).await;
        assert_eq!(core.jobs().len(), 1);
        let j = core.jobs()[0].clone();
        assert!(j.req.record_live && j.title.starts_with("东方甄选 - "), "{}", j.title);
        assert_eq!(subs::view(&core).unwrap()["subs"][0]["live"], true);
        // 流自己断了，这一场还在播：录到的存好，隔一会儿接着录第二段
        std::fs::write(dir.path().join("end"), "").unwrap();
        until("第一段录完", &core, || is(&core, sub, &[("live:s1", "done")])).await;
        check(&core, sub).await.unwrap();
        assert!(is(&core, sub, &[("live:s1", "done")]), "不到一分钟就断了的，隔一会儿再录");
        ready(&core, sub);
        check(&core, sub).await.unwrap();
        until("第二段在录", &core, || is(&core, sub, &[("live:s1", "done"), ("live:s1#2", "queued")]) && !recordings(&core, sub).is_empty()).await;
        // 直接换了一场：上一段先存好，再录新的
        until("录到了东西", &core, || recordings(&core, sub).iter().all(|j| j.got > 0.0)).await;
        set("80000001", Some("s2"));
        assert!(check(&core, sub).await.unwrap());
        until("第二段存好了", &core, || !busy(&core, sub)).await;
        check(&core, sub).await.unwrap();
        until("第三段在录", &core, || is(&core, sub, &[("live:s1", "done"), ("live:s1#2", "done"), ("live:s2", "queued")]) && recordings(&core, sub).iter().any(|j| j.got > 0.0)).await;
        // 下播：第一次不算
        set("80000001", None);
        check(&core, sub).await.unwrap();
        assert_eq!(recordings(&core, sub).len(), 1);
        check(&core, sub).await.unwrap();
        until("下播以后存好", &core, || is(&core, sub, &[("live:s1", "done"), ("live:s1#2", "done"), ("live:s2", "done")])).await;
        assert_eq!(core.lib.count().unwrap(), 3);
        assert!(subs::view(&core).unwrap()["subs"][0].get("live").is_none());
    }

    /// 人停的、取消的，这一场不再录；想录可以再点
    #[cfg(unix)]
    #[tokio::test]
    async fn stopped_by_hand_stays_stopped() {
        let (_dir, core) = core().await;
        set("80000002", Some("a"));
        let sub = subs::insert_room(&core, "https://live.douyin.com/80000002", "甲", None, "auto", "best").unwrap();
        check(&core, sub).await.unwrap();
        until("在录", &core, || recordings(&core, sub).iter().any(|j| j.got > 0.0)).await;
        core.act(core.jobs()[0].id, JobAction::Stop).unwrap();
        until("存好了", &core, || is(&core, sub, &[("live:a", "done")])).await;
        ready(&core, sub);
        check(&core, sub).await.unwrap();
        assert!(is(&core, sub, &[("live:a", "done")]), "人停的不接着录");
        let v = subs::view(&core).unwrap();
        assert_eq!(v["items"][0]["onAir"], true);
        let first = v["items"][0]["id"].as_i64().unwrap();
        subs::item_act(&core, first, "again").unwrap();
        assert!(subs::item_act(&core, first, "again").is_err(), "已经在录了");
        until("又在录", &core, || recordings(&core, sub).iter().any(|j| j.got > 0.0)).await;
        let id = recordings(&core, sub)[0].id;
        core.act(id, JobAction::Cancel).unwrap();
        assert!(is(&core, sub, &[("live:a", "done"), ("live:a#2", "skipped")]));
        check(&core, sub).await.unwrap();
        assert!(core.jobs().iter().all(|j| !j.state.is_active()), "取消的不接着录");
    }

    /// 没录成：隔 2、4、8……分钟再试，下载列表里只留一个失败的任务
    #[cfg(unix)]
    #[tokio::test]
    async fn failures_back_off() {
        let (dir, core) = core().await;
        std::fs::write(dir.path().join("die"), "").unwrap();
        set("80000003", Some("a"));
        let sub = subs::insert_room(&core, "https://live.douyin.com/80000003", "甲", None, "auto", "best").unwrap();
        let retry = || core.lib.with_db(|db| Ok(db.query_row("SELECT tries, retry_at FROM sub_items WHERE sub_id = ?1", [sub], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?)).unwrap();
        for n in 1..=3 {
            check(&core, sub).await.unwrap();
            until("没录成", &core, || is(&core, sub, &[("live:a", "failed")]) && retry().0 == n).await;
            let wait = retry().1 - crate::util::now_ms();
            assert!((EVERY_MS * (1 << n) - 20_000..=EVERY_MS * (1 << n)).contains(&wait), "第 {n} 次以后隔 {wait}ms");
            check(&core, sub).await.unwrap();
            assert_eq!((core.jobs().len(), retry().0), (1, n), "没到时候不试");
            ready(&core, sub);
        }
        std::fs::remove_file(dir.path().join("die")).unwrap();
        check(&core, sub).await.unwrap();
        until("录起来了", &core, || !recordings(&core, sub).is_empty()).await;
    }

    /// 录到一半断网：直播间也查不成，录着的照样两分钟后停下来存好；正在播的查得勤，网好了接着录
    #[cfg(unix)]
    #[tokio::test]
    async fn network_lost_while_recording() {
        let (dir, core) = core().await;
        set("80000005", Some("a"));
        let sub = subs::insert_room(&core, "https://live.douyin.com/80000005", "甲", None, "auto", "best").unwrap();
        check(&core, sub).await.unwrap();
        until("在录", &core, || recordings(&core, sub).iter().any(|j| j.got > 0.0)).await;
        std::fs::write(dir.path().join("hang"), "").unwrap();
        ROOMS.lock().unwrap().as_mut().unwrap().remove("80000005");
        core.lib.with_db(|db| Ok(db.execute("UPDATE subs SET last_check = 0, fails = 7", [])?)).unwrap();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        check_due(&core).await;
        assert_eq!(recordings(&core, sub).len(), 1, "还没到两分钟");
        for g in core.live.growth.lock().unwrap().values_mut() {
            g.1 -= STALL_MS;
        }
        check_due(&core).await;
        until("存好了", &core, || is(&core, sub, &[("live:a", "done")])).await;
        let ago = |ms: i64| core.lib.with_db(|db| Ok(db.execute("UPDATE subs SET last_check = ?1", [crate::util::now_ms() - ms])?)).unwrap();
        ago(EVERY_MS * 2 - 10_000);
        assert!(due(&core).unwrap().is_empty());
        ago(EVERY_MS * 2 + 1000);
        assert_eq!(due(&core).unwrap(), [sub], "失败过很多次，正在播的也只隔两分钟");
    }

    /// 只提醒：开播记一条，不录；点了才录；下播了没录的写成 over、不能再录
    #[cfg(unix)]
    #[tokio::test]
    async fn notify_only() {
        let (_dir, core) = core().await;
        set("6", Some("2026-12-30 13:30:16"));
        let id = add(&core, "https://live.bilibili.com/6", "notify", "best").await;
        // 连不上网的机器上，地址检查这一步就过不去，直接写表
        let sub = match id {
            Ok(i) => i.unwrap(),
            Err(_) => subs::insert_room(&core, "https://live.bilibili.com/7734200", "某主播", None, "notify", "best").unwrap(),
        };
        set("7734200", Some("2026-12-30 13:30:16"));
        check(&core, sub).await.unwrap();
        check(&core, sub).await.unwrap();
        let v = subs::view(&core).unwrap();
        assert_eq!((v["subs"][0]["title"].as_str(), v["subs"][0]["kind"].as_str(), v["subs"][0]["fresh"].as_i64()), (Some("某主播"), Some("live"), Some(1)));
        assert!(core.jobs().is_empty());
        let item = v["items"][0]["id"].as_i64().unwrap();
        subs::item_act(&core, item, "skip").unwrap();
        subs::item_act(&core, item, "new").unwrap();
        set("7734200", None);
        check(&core, sub).await.unwrap();
        check(&core, sub).await.unwrap();
        assert!(is(&core, sub, &[("live:2026-12-30 13:30:16", "over")]));
        assert!(subs::item_act(&core, item, "download").is_err() && subs::item_act(&core, item, "new").is_err());
        assert_eq!(subs::fresh_total(&core), 0);
    }

    /// 查不成的越隔越久，三次才写出来；直播间不算进「什么时候叫醒」；开播的消息两种都推
    #[tokio::test]
    async fn schedule_and_news() {
        let (_dir, core) = core().await;
        let sub = subs::insert_room(&core, "https://live.douyin.com/80000009", "甲", None, "notify", "best").unwrap();
        assert!(subs::next_due(&core).is_none() && subs::due(&core).unwrap().is_empty() && due(&core).unwrap().is_empty());
        let ago = |ms: i64| core.lib.with_db(|db| Ok(db.execute("UPDATE subs SET last_check = ?1", [crate::util::now_ms() - ms])?)).unwrap();
        ago(EVERY_MS);
        assert_eq!(due(&core).unwrap(), [sub]);
        for n in 1..=3 {
            assert!(check(&core, sub).await.is_err());
            assert_eq!(subs::view(&core).unwrap()["subs"][0]["error"].is_string(), n == 3);
        }
        ago(EVERY_MS * 7);
        assert!(due(&core).unwrap().is_empty());
        ago(EVERY_MS * 8);
        set("80000009", Some("x"));
        let mut rx = core.subscribe();
        assert_eq!(check_due(&core).await, 1);
        let mut news = vec![];
        while let Ok(e) = rx.try_recv() {
            if let crate::model::Event::Subs { news: n, .. } = e {
                news.extend(serde_json::to_value(n).unwrap().as_array().unwrap().clone());
            }
        }
        assert_eq!(news, [json!({"id": sub, "title": "甲", "n": 1, "held": false, "live": "on"})]);
        assert!(subs::view(&core).unwrap()["subs"][0]["error"].is_null());
    }
}
