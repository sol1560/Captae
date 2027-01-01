//! 直链的 Rust 下载器。`aria2::download` 在这几种情况把直链交给这里：
//! - 没有 aria2c（手机上，`tools::Runner::has`）；
//! - 代理是 socks（aria2 不支持 socks，交给它就成了悄悄直连；这里用的 reqwest 认 socks5 / socks5h，带用户名密码的也认）；
//! - 要拦内网地址的任务（服务器模式的全部、插件交来的）：这里用的客户端每连一次都查，跳转以后的地址也查得到，aria2c 自己跟着跳转走、拦不住。
//!
//! 按 Range 续传。下到一半的文件直接写在保存位置，旁边放一个和 aria2 同名的标记文件 `<文件>.aria2`，
//! 队列里现成的规矩就都能接着用：同名文件旁边有标记 = 这个任务自己没下完、接着下；没有标记 = 已经有的文件、换个名字；
//! 取消、失败时连同标记一起删（`queue.rs` 的 `cleanup_partial`）。
//! 标记里存 JSON：链接、总大小、ETag / Last-Modified。续传时带 `If-Range`，服务器上的文件换过了就回整个文件，从头下。
//!
//! **多路**（1.0）：文件够大（8 MB 起）、服务器认 Range 时分成几路同时下（设置里的「下载加速」，最多 8 路，每路至少 2 MB）。
//! 先用 `Range: bytes=0-0` 问一次：回 206 并且说得出总大小才分。文件先占到整个大小，各路各写各的一段；
//! 每一路都是 `ctx.http` 发的请求，所以每一路（连同它跟的跳转）都过内网地址检查。标记里多记各路下到了哪（`parts`），断了、暂停了接着各路下。
//! 退回一路、从头下的几种情况：服务器不认 Range（问的时候不回 206）；中途某一路拿到的不是 206（文件换过了、不让同时连几路：200、403、416、429、503）。
//!
//! **设置里打开「直链用 Captae 自己的下载器」**（`ownDirect`，测试中，用来换掉 aria2）：桌面端的直链也都走这里，最多 16 路，另外多两样：
//! - 哪一路先下完，就从剩得最多的那一路分一半过来接着下，不会最后只剩一路慢慢拖；
//! - 下到一半网站嫌连接多（403 / 429 / 503）：少开几路接着下，已经下到的留着，不从头来。
//!
//! 开关关着时这两样都不做，原来走这里的几种情况和以前一样。
//!
//! 以后：iOS 的直链交给后台 URLSession（见 work/mobile/PLAN.md 5.4）。

use super::{Ctx, Output, SpeedMeter};
use crate::util::mb;
use anyhow::Result;
use futures_util::stream::FuturesUnordered;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;

/// 网络断了最多接着试几次（和 aria2 的 `--max-tries=5` 一样），每次隔 2 秒。有进展就重新数
const TRIES: u32 = 5;
const RETRY_WAIT: Duration = Duration::from_secs(2);
/// 对方连上了却一直不发数据（不回响应头，或者发到一半停住）等多久算断了：和 aria2c 的 `--timeout` 默认值一样。
/// 客户端只有连接超时（15 秒，`net.rs`），没有这一条的话任务会一直停在「下载中」，不报错也不重试
const STALL: Duration = Duration::from_secs(60);
/// 进度最多每 250 毫秒报一次（每次报都会推一个任务事件给界面）
const TICK: Duration = Duration::from_millis(250);
/// 多路：最多几路；每一路至少多大；文件至少多大才分。测试里用小的（现做的测试片只有几百 KB）
const MAX_PARTS: usize = 8;
/// 打开了 `ownDirect` 时最多几路（和「下载加速」的「最快」、aria2 的上限一样）
const MAX_PARTS_OWN: usize = 16;
const PART_MIN: u64 = if cfg!(test) { 16 * 1024 } else { 2 * 1024 * 1024 };
const MULTI_MIN: u64 = if cfg!(test) { 64 * 1024 } else { 8 * 1024 * 1024 };
/// 多路时各路下到了哪，多久往标记里记一次
const MARK_EVERY: Duration = Duration::from_secs(1);

/// 这个地址等数据最多等多久。测试里假网站的 `/stuck.mp4` 那一条用 1 秒；别的照 60 秒（有的测试故意让连接停着等暂停）
fn stall_for(url: &str) -> Duration {
    if cfg!(test) && url.contains("/stuck.mp4") {
        Duration::from_secs(1)
    } else {
        STALL
    }
}

/// 等到点了还没有数据：算一次网络错误（说法和别的读超时一样，「网络不稳定，连接超时了」），照断线的路隔一会儿接着要
fn stalled(url: &str) -> crate::errors::Failure {
    crate::errors::classify(&format!("no data for {} seconds: the read operation timed out", stall_for(url).as_secs()), url)
}

/// 发请求、等响应头，最多等 [`stall_for`]
async fn send(r: reqwest::RequestBuilder, url: &str) -> std::result::Result<reqwest::Response, crate::errors::Failure> {
    match tokio::time::timeout(stall_for(url), r.send()).await {
        Ok(Ok(resp)) => Ok(resp),
        Ok(Err(e)) => Err(crate::errors::from_reqwest(&e, url)),
        Err(_) => Err(stalled(url)),
    }
}

/// 标记文件里记的东西
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Mark {
    url: String,
    size: Option<u64>,
    etag: Option<String>,
    modified: Option<String>,
    /// 分几路下时各路的范围和下到了哪。有它 = 文件已经占到整个大小，不能再拿文件的长度当「下了多少」
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parts: Option<Vec<Part>>,
}

/// 多路里的一路：文件的第 `from` 到第 `to` 个字节（含），已经写好了 `got` 个
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Part {
    from: u64,
    to: u64,
    got: u64,
}

impl Part {
    fn len(&self) -> u64 {
        self.to - self.from + 1
    }
}

/// 有的错过一会儿就好（网关一时转不过去）：和断线一样隔一会儿再试，试够了次数才报。只在 `ownDirect` 打开时这样
fn passing(status: u16) -> bool {
    matches!(status, 500 | 502 | 504)
}

/// 把 `total` 个字节分成最多 `want` 路，每路至少 `PART_MIN`；分不出两路就是空的（用一路下）
fn split(total: u64, want: usize) -> Vec<Part> {
    let n = (want as u64).min(total / PART_MIN);
    if n < 2 || total < MULTI_MIN {
        return vec![];
    }
    let each = total / n;
    (0..n).map(|i| Part { from: i * each, to: if i == n - 1 { total - 1 } else { (i + 1) * each - 1 }, got: 0 }).collect()
}

fn mark_path(target: &Path) -> PathBuf {
    PathBuf::from(format!("{}.aria2", target.display()))
}

/// `Content-Range: bytes 100-199/1000` 里的总大小（`*` 表示服务器不知道）
fn total_of(content_range: &str) -> Option<u64> {
    content_range.rsplit('/').next().and_then(|s| s.trim().parse().ok())
}

/// 写文件出的错：磁盘满、没权限归成 `disk`，其他照原样
fn io_err(e: std::io::Error) -> anyhow::Error {
    match crate::errors::from_io(&e) {
        Some(f) => f.into(),
        None => e.into(),
    }
}

/// `target` 旁边的标记是不是这个下载器自己写的（JSON；aria2c 写的是它自己的二进制格式）。
/// `aria2::download` 靠它定半截文件交给谁接着下：自己留下的交给 aria2c 的话，它读不了这个标记、直接报错退出
///（2026-12-08 拿 aria2 1.37 实测），任务每次重试都失败，只能取消重来
pub(super) async fn own_mark(target: &Path) -> bool {
    tokio::fs::read(mark_path(target)).await.is_ok_and(|b| serde_json::from_slice::<Mark>(&b).is_ok())
}

async fn save_mark(p: &Path, m: &Mark) -> Result<()> {
    tokio::fs::write(p, serde_json::to_vec(m)?).await.map_err(io_err)
}

/// 录电台流（会一直播下去的音频流）：一个连接一直往 `target` 里写，点了「停止并保存」（`ctx.finish`）或者电台自己断开就返回 Ok，
/// 录到的部分由 `aria2::record` 整理（和交给 aria2c 录时一样）。连不上、中途断了返回错误
pub(super) async fn stream(ctx: &Ctx, url: &str, target: &Path) -> Result<()> {
    let req = ctx.h.snapshot().req;
    let mut r = ctx.http.get(url);
    for (k, v) in &req.headers {
        r = r.header(k, v);
    }
    r = ctx.auth.jar().apply(r, url, &req.headers);
    let resp = tokio::select! {
        r = r.send() => r.map_err(|e| crate::errors::from_reqwest(&e, url))?,
        _ = ctx.finish.cancelled() => {
            ctx.note_stopping();
            return Ok(());
        }
    };
    if !resp.status().is_success() {
        return Err(crate::errors::http_status(resp.status().as_u16(), url).into());
    }
    let mut file = tokio::fs::File::create(target).await.map_err(io_err)?;
    let mut meter = SpeedMeter::default();
    let mut got = 0u64;
    let mut last = Instant::now() - TICK;
    let mut body = resp.bytes_stream();
    loop {
        let chunk = tokio::select! {
            c = body.next() => c,
            _ = ctx.finish.cancelled() => {
                ctx.note_stopping();
                break;
            }
        };
        match chunk {
            Some(Ok(b)) => {
                // 不攒着：Captae 中途被结束时，录到的都已经在文件里
                file.write_all(&b).await.map_err(io_err)?;
                got += b.len() as u64;
                if last.elapsed() >= TICK {
                    last = Instant::now();
                    file.flush().await.map_err(io_err)?;
                    let sp = meter.push(got as f64);
                    ctx.h.update(|j| {
                        j.got = mb(got as f64);
                        j.speed = mb(sp);
                    });
                }
            }
            Some(Err(e)) => {
                file.flush().await.map_err(io_err)?;
                return Err(crate::errors::from_reqwest(&e, url).into());
            }
            // 电台自己断开了（直播结束）
            None => break,
        }
    }
    file.flush().await.map_err(io_err)?;
    Ok(())
}

/// 下载 `url` 到 `target`（文件名、换名字、任务上记的路径已经由 `aria2::download` 定好）
pub async fn run(ctx: &Ctx, url: &str, target: &Path) -> Result<Output> {
    if ctx.live() {
        // 电台流要 ffmpeg 整理成能拖动的文件，手机上还没有 ffmpeg（M3）。有 ffmpeg 的走 `stream`（aria2::record）
        anyhow::bail!("{}", crate::tr!("手机上还不能录电台直播"));
    }
    let req = ctx.h.snapshot().req;
    let jar = ctx.auth.jar();
    let mark_p = mark_path(target);
    // 接着下的前提：文件和标记都在、标记记的是同一个链接
    let mut old: Option<Mark> = match tokio::fs::read(&mark_p).await {
        Ok(b) if target.exists() => serde_json::from_slice(&b).ok().filter(|m: &Mark| m.url == url),
        _ => None,
    };
    let own = ctx.settings.own_direct;
    let want = req.threads.unwrap_or(ctx.settings.threads).clamp(1, if own { MAX_PARTS_OWN } else { MAX_PARTS } as u32) as usize;
    let mut meter = SpeedMeter::default();
    // 多路试过、退回来了：这次就用一路从头下
    let mut single_only = want < 2;
    // 上次是分几路下的、没下完：各路接着下。文件的大小对不上（被动过）就从头来
    if let Some(m) = old.take_if(|m| m.parts.is_some()) {
        let len = tokio::fs::metadata(target).await.map(|x| x.len()).unwrap_or(0);
        if m.size == Some(len) && len > 0 {
            let had: u64 = m.parts.iter().flatten().map(|p| p.got).sum();
            ctx.h.update(|j| j.log(crate::tr!("从 {size} MB 处接着下", size = crate::i18n::decimal(mb(had as f64), 1))));
            if multi(ctx, url, target, &mark_p, m, &req, &jar, &mut meter, own.then_some(want)).await? {
                return finish(ctx, len, &mark_p, target).await;
            }
        }
        single_only = true;
    }
    let mut mark = match old {
        Some(m) => m,
        None => {
            // 从头下：旁边先放标记，表示「这是我没下完的」
            let mut m = Mark { url: url.to_string(), ..Default::default() };
            save_mark(&mark_p, &m).await?;
            let file = tokio::fs::File::create(target).await.map_err(io_err)?;
            // 文件够大、服务器认 Range：分几路下
            if !single_only {
                if let Some((total, etag, modified)) = ask_range(ctx, url, &req, &jar).await {
                    let parts = split(total, want);
                    if !parts.is_empty() {
                        // 先占到整个大小（盘不够这里就报），各路各写各的一段
                        file.set_len(total).await.map_err(io_err)?;
                        drop(file);
                        let n = parts.len();
                        let multi_mark = Mark { url: url.to_string(), size: Some(total), etag, modified, parts: Some(parts) };
                        save_mark(&mark_p, &multi_mark).await?;
                        ctx.h.update(|j| j.log(crate::tr!("分 {n} 路下载", n = n)));
                        if multi(ctx, url, target, &mark_p, multi_mark, &req, &jar, &mut meter, own.then_some(want)).await? {
                            return finish(ctx, total, &mark_p, target).await;
                        }
                        // 退回一路：文件清空、标记换回一路的，从头下
                        ctx.h.update(|j| j.log(crate::tr!("这个服务器不让分几路下，改成一路从头下")));
                        save_mark(&mark_p, &m).await?;
                        tokio::fs::File::create(target).await.map_err(io_err)?;
                    }
                }
            }
            m.parts = None;
            m
        }
    };
    let mut fails = 0u32;
    loop {
        let have = tokio::fs::metadata(target).await.map(|m| m.len()).unwrap_or(0);
        if mark.size.is_some_and(|t| t > 0 && have == t) {
            break;
        }
        let mut r = ctx.http.get(url);
        for (k, v) in &req.headers {
            r = r.header(k, v);
        }
        r = jar.apply(r, url, &req.headers);
        if have > 0 {
            r = r.header(reqwest::header::RANGE, format!("bytes={have}-"));
            if let Some(v) = mark.etag.as_ref().or(mark.modified.as_ref()) {
                r = r.header(reqwest::header::IF_RANGE, v);
            }
        }
        let resp = match send(r, url).await {
            Ok(r) => r,
            Err(f) => {
                fails += 1;
                if !matches!(f.code, crate::errors::ErrorCode::Network) || fails > TRIES {
                    return Err(f.into());
                }
                tokio::time::sleep(RETRY_WAIT).await;
                continue;
            }
        };
        let status = resp.status().as_u16();
        let hv = |k: reqwest::header::HeaderName| resp.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
        // 请求的范围超出文件：手上的已经是整个文件
        if status == 416 && have > 0 {
            let total = hv(reqwest::header::CONTENT_RANGE).as_deref().and_then(total_of);
            if total.is_none_or(|t| t == have) {
                mark.size = Some(have);
                break;
            }
        }
        if !resp.status().is_success() {
            fails += 1;
            if own && passing(status) && fails <= TRIES {
                tokio::time::sleep(RETRY_WAIT).await;
                continue;
            }
            return Err(crate::errors::http_status(status, url).into());
        }
        let resumed = status == 206 && have > 0;
        let (mut file, mut got) = if resumed {
            ctx.h.update(|j| j.log(crate::tr!("从 {size} MB 处接着下", size = crate::i18n::decimal(mb(have as f64), 1))));
            let f = tokio::fs::OpenOptions::new().append(true).open(target).await.map_err(io_err)?;
            if mark.size.is_none() {
                mark.size = hv(reqwest::header::CONTENT_RANGE).as_deref().and_then(total_of);
            }
            (f, have)
        } else {
            // 回的是整个文件（第一次下，或者服务器不认 Range / 文件换过了）：从头写，记下大小和校验值
            mark.size = resp.content_length().filter(|n| *n > 0);
            mark.etag = hv(reqwest::header::ETAG).filter(|e| !e.starts_with("W/"));
            mark.modified = hv(reqwest::header::LAST_MODIFIED);
            save_mark(&mark_p, &mark).await?;
            (tokio::fs::File::create(target).await.map_err(io_err)?, 0)
        };
        if let Some(t) = mark.size {
            ctx.h.update(|j| j.size = mb(t as f64));
        }
        let start = got;
        let mut last = Instant::now() - TICK;
        let mut stream = resp.bytes_stream();
        let mut broke: Option<crate::errors::Failure> = None;
        loop {
            let chunk = match tokio::time::timeout(stall_for(url), stream.next()).await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(_) => {
                    broke = Some(stalled(url));
                    break;
                }
            };
            match chunk {
                Ok(b) => {
                    file.write_all(&b).await.map_err(io_err)?;
                    got += b.len() as u64;
                    if last.elapsed() >= TICK {
                        last = Instant::now();
                        let sp = meter.push(got as f64);
                        ctx.h.update(|j| {
                            j.got = mb(got as f64);
                            j.speed = mb(sp);
                        });
                    }
                }
                Err(e) => {
                    broke = Some(crate::errors::from_reqwest(&e, url));
                    break;
                }
            }
        }
        file.flush().await.map_err(io_err)?;
        drop(file);
        let short = mark.size.is_some_and(|t| got < t);
        if broke.is_none() && !short {
            mark.size = Some(got);
            break;
        }
        // 下到一半断了：有进展就重新数次数，隔一会儿从断的地方接着下
        if got > start {
            fails = 0;
        }
        fails += 1;
        if fails > TRIES {
            return Err(match broke {
                Some(f) => f.into(),
                None => anyhow::anyhow!("{}", crate::tr!("服务器没把文件发完")),
            });
        }
        tokio::time::sleep(RETRY_WAIT).await;
    }
    finish(ctx, mark.size.unwrap_or(0), &mark_p, target).await
}

/// 下完了：进度拨满，去掉标记，这个文件就是成品
async fn finish(ctx: &Ctx, total: u64, mark_p: &Path, target: &Path) -> Result<Output> {
    let total = total as f64;
    ctx.h.update(|j| {
        j.got = mb(total);
        j.size = mb(total);
        j.speed = 0.0;
    });
    let _ = tokio::fs::remove_file(mark_p).await;
    Ok(Output { path: target.to_path_buf(), format_done: false, reused: false })
}

/// 这次请求带上任务的请求头和登录状态
fn request(ctx: &Ctx, url: &str, req: &crate::AddRequest, jar: &crate::login::Jar) -> reqwest::RequestBuilder {
    let mut r = ctx.http.get(url);
    for (k, v) in &req.headers {
        r = r.header(k, v);
    }
    jar.apply(r, url, &req.headers)
}

/// 问一下服务器认不认 Range（`bytes=0-0`）：回 206 并且说得出总大小，就回（总大小、ETag、Last-Modified）。
/// 别的情况（不认、连不上、要登录……）都回 None：照原来的一路去下，该报什么错由那一路报
async fn ask_range(ctx: &Ctx, url: &str, req: &crate::AddRequest, jar: &crate::login::Jar) -> Option<(u64, Option<String>, Option<String>)> {
    let resp = send(request(ctx, url, req, jar).header(reqwest::header::RANGE, "bytes=0-0"), url).await.ok()?;
    if resp.status().as_u16() != 206 {
        return None;
    }
    let hv = |k: reqwest::header::HeaderName| resp.headers().get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    let total = hv(reqwest::header::CONTENT_RANGE).as_deref().filter(|v| v.trim().starts_with("bytes 0-0/")).and_then(total_of)?;
    Some((total, hv(reqwest::header::ETAG).filter(|e| !e.starts_with("W/")), hv(reqwest::header::LAST_MODIFIED)))
}

/// 一路的结局
enum PartEnd {
    Done,
    /// 这个服务器这样下不了（文件换过了、不认这一段）：退回一路从头下
    GiveUp,
    /// 网站不让同时开这么多连接（403 / 429 / 503）
    Busy(u16),
}

/// 正在下的一路。`to` 会往前挪：别的路闲下来时，把这一路后面的一半分走
struct Lane {
    from: u64,
    to: AtomicU64,
    got: AtomicU64,
    /// 这次是什么时候开始要的、那时已经有多少、上一次收到数据是什么时候：算这一路有多快、是不是卡住了。
    /// 网站不让连、排队等了一阵再开始的，从再开始的那一刻重新算
    began: std::sync::Mutex<Option<(Instant, u64, Instant)>>,
    /// 这一截是第几次换连接要了（连上了一直不来数据的整个交给别的连接，[`take_over`]）
    again: u32,
    /// 整个交出去了，这一路不用下了
    gone: tokio::sync::Notify,
}

impl Lane {
    fn new(p: &Part) -> Arc<Lane> {
        Lane::nth(p, 0)
    }
    fn nth(p: &Part, again: u32) -> Arc<Lane> {
        Arc::new(Lane { again, gone: Default::default(), from: p.from, to: AtomicU64::new(p.to), got: AtomicU64::new(p.got.min(p.len())), began: Default::default() })
    }
    fn to(&self) -> u64 {
        self.to.load(Ordering::SeqCst)
    }
    fn len(&self) -> u64 {
        self.to() + 1 - self.from
    }
    /// 写好了多少。分走后一半的那一刻手上可能正写着一块，写完会超出新的结尾一点（内容一样），不多算
    fn got(&self) -> u64 {
        self.got.load(Ordering::SeqCst).min(self.len())
    }
    fn left(&self) -> u64 {
        self.len() - self.got()
    }
    fn part(&self) -> Part {
        Part { from: self.from, to: self.to(), got: self.got() }
    }
    /// 每秒多少字节。刚开始的那一会儿看不准，回 None；一直没来数据的过一会儿才算 0
    fn rate(&self) -> Option<f64> {
        let (at, had, _) = (*self.began.lock().unwrap())?;
        let (secs, n) = (at.elapsed().as_secs_f64(), self.got().saturating_sub(had));
        (secs >= if n > 0 { 0.3 } else { 1.5 }).then(|| n as f64 / secs)
    }
    /// 卡住了：好一会儿没来数据。换过连接还这样的，等得更久一些；换过两次就不再换（服务器本来就慢，照平常的超时、重试来）
    fn stuck(&self) -> bool {
        self.again < 2 && self.began.lock().unwrap().is_some_and(|(_, _, last)| last.elapsed() > Duration::from_secs(3 << self.again))
    }
}

/// 从还要最久才能下完的那一路分一截后面的出来。几路一样快时就是剩得最多的分走一半；有一路特别慢的话分走大部分，
/// 不让别的都下完了、最后剩它一路拖着；卡住不来数据的整个接过来，原来那个连接不要了。没有值得分的就是 None
fn take_over(lanes: &[Arc<Lane>]) -> Option<Arc<Lane>> {
    // 慢的那一路，剩得不多也分；分出来的两边都至少这么大
    const PIECE: u64 = PART_MIN / 8;
    if let Some(l) = lanes.iter().find(|l| l.left() > 0 && l.from + l.got() > 0 && l.stuck()) {
        let (to, from) = (l.to(), l.from + l.got());
        l.to.store(from - 1, Ordering::SeqCst);
        l.gone.notify_one();
        return Some(Lane::nth(&Part { from, to, got: 0 }, l.again + 1));
    }
    let known: Vec<f64> = lanes.iter().filter_map(|l| l.rate()).collect();
    let usual = if known.is_empty() { 1.0 } else { (known.iter().sum::<f64>() / known.len() as f64).max(1.0) };
    let secs = |l: &Lane| l.left() as f64 / l.rate().unwrap_or(usual).max(1.0);
    let worth = |l: &Lane| l.left() >= PART_MIN * 2 || (l.left() >= PIECE * 2 && l.rate().is_some() && secs(l) > 1.5);
    let slow = lanes.iter().filter(|l| worth(l)).max_by(|a, b| secs(a).total_cmp(&secs(b)))?;
    let (to, left) = (slow.to(), slow.left());
    // 两边差不多同时下完：按快慢分
    let share = (usual / (usual + slow.rate().unwrap_or(usual))).clamp(0.5, 0.95);
    let from = to + 1 - ((left as f64 * share) as u64).clamp(PIECE, left - PIECE);
    slow.to.store(from - 1, Ordering::SeqCst);
    Some(Lane::new(&Part { from, to, got: 0 }))
}

/// 分几路下（或者接着下）`mark.parts` 里的各段。都下完回 true；要退回一路回 false；别的错（断网试够了次数、盘满）照原样报，
/// 这时各路下到了哪已经记进标记，重试时接着下。
/// `own`：打开了 `ownDirect` 时同时最多几路；None 是原来的做法（不重新分、网站嫌连接多就退回一路）
#[allow(clippy::too_many_arguments)]
async fn multi(ctx: &Ctx, url: &str, target: &Path, mark_p: &Path, mut mark: Mark, req: &crate::AddRequest, jar: &crate::login::Jar, meter: &mut SpeedMeter, own: Option<usize>) -> Result<bool> {
    let total = mark.size.unwrap_or(0);
    let validator = mark.etag.clone().or(mark.modified.clone());
    let mut lanes: Vec<Arc<Lane>> = mark.parts.iter().flatten().map(Lane::new).collect();
    ctx.h.update(|j| j.size = mb(total as f64));
    let sum = |lanes: &[Arc<Lane>]| lanes.iter().map(|l| l.got()).sum::<u64>();
    let snapshot = |mark: &mut Mark, lanes: &[Arc<Lane>]| mark.parts = Some(lanes.iter().filter(|l| l.len() > 0).map(|l| l.part()).collect());
    let start = |l: Arc<Lane>| {
        let v = validator.as_deref();
        async move {
            *l.began.lock().unwrap() = Some((Instant::now(), l.got(), Instant::now()));
            let r = tokio::select! {
                r = one_part(ctx, url, target, &l, v, req, jar, own.is_some()) => r,
                _ = l.gone.notified() => Ok(PartEnd::Done),
            };
            (r, l)
        }
    };
    let mut waiting: VecDeque<Arc<Lane>> = lanes.iter().filter(|l| l.left() > 0).cloned().collect();
    let mut limit = own.unwrap_or(usize::MAX);
    let mut futs = FuturesUnordered::new();
    let mut tick = tokio::time::interval(TICK);
    let mut saved = Instant::now();
    // 一路都没在下、网站还是不让连：连着几回了，上一回下到了多少
    let mut refused = (0u32, 0u64);
    loop {
        while futs.len() < limit {
            if let Some(l) = waiting.pop_front() {
                futs.push(start(l));
            } else if let Some(l) = own.and_then(|_| take_over(&lanes)) {
                lanes.push(l.clone());
                futs.push(start(l));
            } else {
                break;
            }
        }
        tokio::select! {
            r = futs.next() => match r {
                None => break,
                Some((Ok(PartEnd::Done), _)) => {}
                Some((Ok(PartEnd::GiveUp), _)) => return Ok(false),
                Some((Ok(PartEnd::Busy(status)), l)) => {
                    let have = sum(&lanes);
                    // 一个字节都没拿到：这个网站根本不让这样下
                    if own.is_none() || (futs.is_empty() && have == 0) {
                        return Ok(false);
                    }
                    waiting.push_back(l);
                    if !futs.is_empty() {
                        // 别的路还在下：就留这几路，它们下完了再轮到这一段
                        if limit > futs.len() {
                            limit = futs.len();
                            ctx.h.update(|j| j.log(crate::tr!("网站不让开这么多连接，改成 {n} 路接着下", n = limit)));
                        }
                        continue;
                    }
                    limit = 1;
                    refused = if have > refused.1 { (1, have) } else { (refused.0 + 1, have) };
                    if refused.0 > TRIES {
                        snapshot(&mut mark, &lanes);
                        let _ = save_mark(mark_p, &mark).await;
                        return Err(crate::errors::http_status(status, url).into());
                    }
                    tokio::time::sleep(RETRY_WAIT).await;
                }
                Some((Err(e), _)) => {
                    drop(futs);
                    snapshot(&mut mark, &lanes);
                    let _ = save_mark(mark_p, &mark).await;
                    return Err(e);
                }
            },
            _ = tick.tick() => {
                let sum = sum(&lanes);
                let sp = meter.push(sum as f64);
                ctx.h.update(|j| {
                    j.got = mb(sum as f64);
                    j.speed = mb(sp);
                });
                if saved.elapsed() >= MARK_EVERY {
                    saved = Instant::now();
                    snapshot(&mut mark, &lanes);
                    save_mark(mark_p, &mark).await?;
                }
            }
        }
    }
    Ok(true)
}

/// 下一路：从 `from + 已经写好的` 到 `to`（下的中途 `to` 可能往前挪）。断了从断的地方接着要，试够了次数才报错
#[allow(clippy::too_many_arguments)]
async fn one_part(ctx: &Ctx, url: &str, target: &Path, p: &Lane, validator: Option<&str>, req: &crate::AddRequest, jar: &crate::login::Jar, own: bool) -> Result<PartEnd> {
    use tokio::io::AsyncSeekExt;
    let mut file = tokio::fs::OpenOptions::new().write(true).open(target).await.map_err(io_err)?;
    let mut fails = 0u32;
    loop {
        let done = p.got();
        if p.left() == 0 {
            return Ok(PartEnd::Done);
        }
        let start = p.from + done;
        let mut r = request(ctx, url, req, jar).header(reqwest::header::RANGE, format!("bytes={start}-{}", p.to()));
        if let Some(v) = validator {
            r = r.header(reqwest::header::IF_RANGE, v);
        }
        let resp = match send(r, url).await {
            Ok(r) => r,
            Err(f) => {
                fails += 1;
                if !matches!(f.code, crate::errors::ErrorCode::Network) || fails > TRIES {
                    return Err(f.into());
                }
                tokio::time::sleep(RETRY_WAIT).await;
                continue;
            }
        };
        let status = resp.status().as_u16();
        let range_ok = resp.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.trim().starts_with(&format!("bytes {start}-")));
        if status != 206 || !range_ok {
            // 200（文件换过了，或者这次不认 Range）、416，还有回的不是要的那一段：退回一路
            if matches!(status, 200 | 206 | 416) {
                return Ok(PartEnd::GiveUp);
            }
            // 不让同时连几路
            if matches!(status, 403 | 429 | 503) {
                return Ok(PartEnd::Busy(status));
            }
            fails += 1;
            if own && passing(status) && fails <= TRIES {
                tokio::time::sleep(RETRY_WAIT).await;
                continue;
            }
            return Err(crate::errors::http_status(status, url).into());
        }
        file.seek(std::io::SeekFrom::Start(start)).await.map_err(io_err)?;
        let before = done;
        let mut stream = resp.bytes_stream();
        let mut broke: Option<crate::errors::Failure> = None;
        while p.left() > 0 {
            match tokio::time::timeout(stall_for(url), stream.next()).await {
                Ok(Some(Ok(b))) => {
                    // 多给的不要（不写到下一路的地方去）
                    let n = (b.len() as u64).min(p.left()) as usize;
                    file.write_all(&b[..n]).await.map_err(io_err)?;
                    // 写进文件了才算数：标记里记的「下到了哪」不能比盘上实际有的多
                    file.flush().await.map_err(io_err)?;
                    p.got.fetch_add(n as u64, Ordering::SeqCst);
                    if let Some(b) = p.began.lock().unwrap().as_mut() {
                        b.2 = Instant::now();
                    }
                }
                Ok(Some(Err(e))) => {
                    broke = Some(crate::errors::from_reqwest(&e, url));
                    break;
                }
                Ok(None) => break,
                Err(_) => {
                    broke = Some(stalled(url));
                    break;
                }
            }
        }
        if p.left() == 0 {
            return Ok(PartEnd::Done);
        }
        // 这一路断了：有进展就重新数次数，隔一会儿从断的地方接着要
        if p.got() > before {
            fails = 0;
        }
        fails += 1;
        if fails > TRIES {
            return Err(match broke {
                Some(f) => f.into(),
                None => anyhow::anyhow!("{}", crate::tr!("服务器没把文件发完")),
            });
        }
        tokio::time::sleep(RETRY_WAIT).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_total() {
        assert_eq!(total_of("bytes 100-199/1000"), Some(1000));
        assert_eq!(total_of("bytes */4096"), Some(4096));
        assert_eq!(total_of("bytes 0-99/*"), None);
        assert_eq!(mark_path(Path::new("/a/b.mp4")), PathBuf::from("/a/b.mp4.aria2"));
    }

    /// 半截文件旁边的标记是谁写的：自己的是 JSON，aria2c 的是二进制
    #[tokio::test]
    async fn tells_its_own_mark_from_aria2s() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.mp4");
        assert!(!own_mark(&f).await, "没有标记");
        save_mark(&mark_path(&f), &Mark { url: "https://a.example/a.mp4".into(), size: Some(10), ..Default::default() }).await.unwrap();
        assert!(own_mark(&f).await);
        // aria2 的控制文件：开头是版本号 00 01，后面是二进制
        std::fs::write(mark_path(&f), [0u8, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0]).unwrap();
        assert!(!own_mark(&f).await);
        std::fs::write(mark_path(&f), b"{}").unwrap();
        assert!(!own_mark(&f).await, "不是标记的 JSON 不算");
    }

    #[test]
    fn parts_cover_the_file_exactly() {
        // 太小的、只要一路的：不分
        assert!(split(MULTI_MIN - 1, 8).is_empty());
        assert!(split(MULTI_MIN * 4, 1).is_empty());
        for (total, want) in [(MULTI_MIN, 8), (MULTI_MIN * 3 + 7, 4), (PART_MIN * 100 + 1, 16), (MULTI_MIN + 5, 8)] {
            let parts = split(total, want);
            assert!(parts.len() >= 2 && parts.len() <= want, "{total} {want}: {}", parts.len());
            assert_eq!(parts[0].from, 0);
            assert_eq!(parts.last().unwrap().to, total - 1);
            for w in parts.windows(2) {
                assert_eq!(w[0].to + 1, w[1].from, "一路接一路，不重不漏");
            }
            assert!(parts.iter().all(|p| p.len() >= PART_MIN && p.got == 0));
            assert_eq!(parts.iter().map(Part::len).sum::<u64>(), total);
        }
        // 旧的标记（没有 parts）照样读得了；有 parts 的存了再读回来一样
        let m: Mark = serde_json::from_str(r#"{"url":"u","size":10,"etag":null,"modified":null}"#).unwrap();
        assert_eq!(m.parts, None);
        assert!(!serde_json::to_string(&m).unwrap().contains("parts"));
        let m = Mark { url: "u".into(), size: Some(100), parts: Some(vec![Part { from: 0, to: 49, got: 7 }, Part { from: 50, to: 99, got: 50 }]), ..Default::default() };
        assert_eq!(serde_json::from_str::<Mark>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
    }

    // ---------------- 多路：对着本机的小网站真的下

    use crate::{AddRequest, Core, JobState, Options, Paths};
    use std::sync::Mutex;

    /// 小网站记下的每个请求：(路径, Range 头)
    type Seen = Arc<Mutex<Vec<(String, String)>>>;

    /// 只听 127.0.0.1 的小网站，给的都是 `body`：
    /// - `/ranged.mp4` 认 Range（带 ETag）；
    /// - `/plain.mp4` 不认 Range，总是回整个文件；
    /// - `/flaky.mp4` 认 Range，但每一段第一次要的时候只发一半就断开；
    /// - `/picky.mp4` 问的时候（bytes=0-0）认 Range，真的分段来要时回 503（不让同时连几路），不带 Range 来要就给整个文件；
    /// - `/stuck.mp4` 说好给这么多，只发一半就停住不动（连接不断）：不带 Range 的每次都这样；带 Range 的，同一个结尾的那一段只卡第一次；
    /// - `/gated.mp4` 认 Range；闸门（返回的第三样）关着时，不是从头开始的那几段只发 1000 个字节就停住不动，开了才发全
    async fn site(body: Vec<u8>) -> (std::net::SocketAddr, Seen, Arc<tokio::sync::watch::Sender<bool>>) {
        use axum::body::Body;
        use axum::http::{header, HeaderMap, StatusCode, Uri};
        use axum::response::IntoResponse;
        let seen: Seen = Arc::default();
        let gate = Arc::new(tokio::sync::watch::channel(false).0);
        let (log, body, gate2) = (seen.clone(), Arc::new(body), gate.clone());
        let app = axum::Router::new().fallback(move |uri: Uri, headers: HeaderMap| {
            let (log, body, gate) = (log.clone(), body.clone(), gate2.clone());
            async move {
                let path = uri.path().to_string();
                let range_h = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let (first_time, first_end) = {
                    let mut g = log.lock().unwrap();
                    let first = !g.iter().any(|(p, r)| *p == path && *r == range_h);
                    // 这个文件里，结尾和这次一样的一段以前要过没有（/stuck.mp4 用）
                    let end = |r: &str| r.rsplit('-').next().unwrap_or("").to_string();
                    let first_end = !g.iter().any(|(p, r)| *p == path && !r.is_empty() && r != "bytes=0-0" && end(r) == end(&range_h));
                    g.push((path.clone(), range_h.clone()));
                    (first, first_end)
                };
                let n = body.len();
                let whole = || ([(header::CONTENT_TYPE, "video/mp4")], body.as_ref().clone()).into_response();
                let range = range_h.strip_prefix("bytes=").and_then(|v| v.split_once('-')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok().unwrap_or(n - 1).min(n - 1))));
                if path == "/stuck.mp4" {
                    let cut = match range {
                        None => Some((0, n - 1, StatusCode::OK)),
                        Some((a, b)) if b > a && first_end => Some((a, b, StatusCode::PARTIAL_CONTENT)),
                        _ => None,
                    };
                    if let Some((a, b, st)) = cut {
                        let half = body[a..a + (b - a) / 2].to_vec();
                        let mut head = vec![(header::CONTENT_TYPE, "video/mp4".to_string()), (header::ETAG, "\"v1\"".to_string()), (header::CONTENT_LENGTH, (b - a + 1).to_string())];
                        if st == StatusCode::PARTIAL_CONTENT {
                            head.push((header::CONTENT_RANGE, format!("bytes {a}-{b}/{n}")));
                        }
                        let chunks = futures_util::stream::once(async move { Ok::<_, std::io::Error>(half) }).chain(futures_util::stream::pending());
                        return (st, axum::response::AppendHeaders(head), Body::from_stream(chunks)).into_response();
                    }
                }
                let (a, b) = match (path.as_str(), range) {
                    ("/plain.mp4", _) | (_, None) => return whole(),
                    ("/picky.mp4", Some((_, b))) if b != 0 => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
                    (_, Some(r)) => r,
                };
                let head = [(header::CONTENT_TYPE, "video/mp4".to_string()), (header::ETAG, "\"v1\"".to_string()), (header::CONTENT_RANGE, format!("bytes {a}-{b}/{n}")), (header::CONTENT_LENGTH, (b - a + 1).to_string())];
                if path == "/flaky.mp4" && first_time && b > a {
                    // 说好给这么多，只发一半就断
                    let half = body[a..a + (b - a) / 2].to_vec();
                    let chunks = futures_util::stream::iter(vec![Ok::<_, std::io::Error>(half), Err(std::io::Error::other("断了"))]);
                    return (StatusCode::PARTIAL_CONTENT, head, Body::from_stream(chunks)).into_response();
                }
                if path == "/gated.mp4" && a > 0 && !*gate.borrow() {
                    let (first, rest) = (body[a..a + 1000].to_vec(), body[a + 1000..=b].to_vec());
                    let open = gate.subscribe();
                    let chunks = futures_util::stream::unfold(Some((first, Some(rest))), move |st| {
                        let mut open = open.clone();
                        async move {
                            let (now, later) = st?;
                            match later {
                                Some(rest) => Some((Ok::<_, std::io::Error>(now), Some((rest, None)))),
                                None => {
                                    // 第二块：等闸门开
                                    let _ = open.wait_for(|x| *x).await;
                                    Some((Ok(now), None))
                                }
                            }
                        }
                    });
                    return (StatusCode::PARTIAL_CONTENT, head, Body::from_stream(chunks)).into_response();
                }
                (StatusCode::PARTIAL_CONTENT, head, body[a..=b].to_vec()).into_response()
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        (addr, seen, gate)
    }

    /// 用 ffmpeg 现做一个几百 KB 的 MP4（下完要进素材库，得是真的视频）
    fn clip(dir: &Path) -> Option<Vec<u8>> {
        let out = dir.join("src.mp4");
        let st = std::process::Command::new(crate::tools::which("ffmpeg")?)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=3", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-pix_fmt", "yuv420p"])
            .arg(&out)
            .status()
            .ok()?;
        st.success().then(|| std::fs::read(&out).ok()).flatten()
    }

    async fn run_job(core: &Core, url: String) -> crate::Job {
        let id = core.add(AddRequest { url, ..Default::default() }).unwrap().id;
        wait_job(core, id).await
    }

    async fn wait_job(core: &Core, id: u64) -> crate::Job {
        for _ in 0..1200 {
            let j = core.job(id).unwrap();
            if matches!(j.state, JobState::Done | JobState::Failed) {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("一分钟了任务还没结束：{:?}", core.job(id).map(|j| j.log));
    }

    /// 服务器模式下直链走自己的下载器：认 Range 的分几路（每一路都是带内网检查的客户端发的），不认的退回一路，
    /// 中途断了从断的地方接着要，不让同时连几路的退回一路从头下。下到的文件和原来的一个字节不差
    #[tokio::test]
    async fn big_files_download_in_parts() {
        let dir = tempfile::tempdir().unwrap();
        let Some(body) = clip(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        assert!(body.len() as u64 >= MULTI_MIN * 2, "测试片要够分几路：{}", body.len());
        let (addr, seen, _gate) = site(body.clone()).await;
        let port = addr.port();
        // 服务器模式拦本机的地址：用测试的域名表给它一个算外网的名字
        crate::net::test_dns::set("pub-parts.captae.test", &["127.0.0.1"], true);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open_server(Options { paths, sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner)).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        core.patch_settings(&serde_json::json!({"autoUpdate": false, "proxyMode": "none", "ffmpegPath": ff, "threads": 16})).unwrap();
        let url = |name: &str| format!("http://pub-parts.captae.test:{port}/{name}");
        // 这个文件收到的带 Range 的请求（任务开始前读取信息的那一次不带 Range，不算）
        let ranges_of = |name: &str| -> Vec<String> { seen.lock().unwrap().iter().filter(|(p, r)| p.trim_start_matches('/') == name && !r.is_empty()).map(|(_, r)| r.clone()).collect() };
        let same = |j: &crate::Job| std::fs::read(j.path.as_ref().unwrap()).unwrap() == body;
        let logged = |j: &crate::Job, what: &str| j.log.iter().any(|l| l.1.contains(what));

        // ---- 认 Range：先问一次（bytes=0-0），再分几路各要各的一段
        let j = run_job(&core, url("ranged.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j), "分几路下到的文件和原来的不一样");
        let r = ranges_of("ranged.mp4");
        assert_eq!(r[0], "bytes=0-0");
        let n = split(body.len() as u64, 8).len();
        assert!(n >= 2 && r.len() == 1 + n, "{n} 路：{r:?}");
        assert!(r[1..].iter().all(|x| x.starts_with("bytes=") && !x.ends_with('-')), "每一路要的是有头有尾的一段：{r:?}");
        assert!(logged(&j, &crate::tr!("分 {n} 路下载", n = n)), "{:?}", j.log);
        assert!(!mark_path(j.path.as_ref().unwrap()).exists(), "下完了标记去掉");

        // ---- 设置里只要一路（下载加速调到 1）：不问、不分
        core.patch_settings(&serde_json::json!({"threads": 1})).unwrap();
        let before = seen.lock().unwrap().len();
        let j = run_job(&core, url("ranged.mp4?one")).await;
        assert!(j.state == JobState::Done && same(&j));
        assert!(seen.lock().unwrap()[before..].iter().all(|x| x.1.is_empty()), "一路：没有带 Range 的请求");
        core.patch_settings(&serde_json::json!({"threads": 16})).unwrap();

        // ---- 不认 Range：问了以后退回一路
        let j = run_job(&core, url("plain.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j));
        assert_eq!(ranges_of("plain.mp4"), ["bytes=0-0"], "只问了一次，之后是不带 Range 的请求");

        // ---- 每一路第一次都只来一半就断：各路从断的地方接着要，最后一个字节不差
        let j = run_job(&core, url("flaky.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j), "断过再接上的文件和原来的不一样");
        assert!(ranges_of("flaky.mp4").len() >= 1 + 2 * n, "每一路至少要了两次：{:?}", ranges_of("flaky.mp4"));

        // ---- 问的时候说认、真分段来要就回 503（不让同时连几路）：退回一路从头下
        let j = run_job(&core, url("picky.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j));
        assert_eq!(seen.lock().unwrap().iter().filter(|x| x.0 == "/picky.mp4").last().map(|x| x.1.clone()).as_deref(), Some(""), "最后是一个不带 Range 的请求");
        assert!(logged(&j, &crate::tr!("这个服务器不让分几路下，改成一路从头下")), "{:?}", j.log);

        // ---- 内网的地址：一个请求都不发（问的那一次也过检查）
        let before = seen.lock().unwrap().len();
        let j = run_job(&core, format!("http://127.0.0.1:{port}/ranged.mp4")).await;
        assert_eq!(j.state, JobState::Failed);
        assert_eq!(seen.lock().unwrap().len(), before, "被拦的任务一个请求都不该到小网站");
    }

    /// 对方连上了、发到一半就停住不动（连接不断）：等到点自己断开，从停住的地方接着要，最后一个字节不差。
    /// 一路的（不带 Range 的那一次和接着要的第一次各卡一回）和分几路的（每一路卡一回）都走一遍。
    /// 没有这个限时的时候任务会一直停在「下载中」（12-04 archive.org 的一个节点就是这样）
    #[tokio::test]
    async fn stalled_connections_are_dropped_and_picked_up() {
        let dir = tempfile::tempdir().unwrap();
        let Some(body) = clip(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let (addr, seen, _gate) = site(body.clone()).await;
        let port = addr.port();
        crate::net::test_dns::set("pub-stuck.captae.test", &["127.0.0.1"], true);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open_server(Options { paths, sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner)).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        let ranged = |from: usize| -> Vec<String> { seen.lock().unwrap()[from..].iter().filter(|(p, r)| p == "/stuck.mp4" && !r.is_empty()).map(|(_, r)| r.clone()).collect() };
        let same = |j: &crate::Job| std::fs::read(j.path.as_ref().unwrap()).unwrap() == body;
        let f = stalled(&format!("http://pub-stuck.captae.test:{port}/stuck.mp4"));
        assert_eq!((f.code, f.code.action()), (crate::errors::ErrorCode::Network, "retry"), "等不到数据算网络问题：{}", f.message);

        // ---- 一路：不带 Range 的那一次只来一半就停住；接着要剩下的，第一次又只来一半，再要一次才给全
        core.patch_settings(&serde_json::json!({"autoUpdate": false, "proxyMode": "none", "ffmpegPath": ff, "threads": 1})).unwrap();
        let t0 = Instant::now();
        let j = run_job(&core, format!("http://pub-stuck.captae.test:{port}/stuck.mp4?one")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j), "停住过再接上的文件和原来的不一样");
        let r = ranged(0);
        assert!(r.len() == 2 && r.iter().all(|x| x.ends_with('-') && x != "bytes=0-"), "接着要了两次，都是从停住的地方起：{r:?}");
        assert!(t0.elapsed() >= Duration::from_secs(2), "等过两回限时");

        // ---- 分几路：每一路第一次只来一半就停住，各自断开、从停住的地方接着要
        core.patch_settings(&serde_json::json!({"threads": 16})).unwrap();
        let before = seen.lock().unwrap().len();
        let j = run_job(&core, format!("http://pub-stuck.captae.test:{port}/stuck.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(same(&j), "分几路、停住过再接上的文件和原来的不一样");
        let n = split(body.len() as u64, 8).len();
        let r = ranged(before);
        assert_eq!(r.len(), 1 + 2 * n, "问一次，每一路要了两次：{r:?}");
    }

    /// 分几路下到一半暂停，再继续：各路从标记里记的地方接着要，已经下完的那一路不重下，下到的文件一个字节不差
    #[tokio::test]
    async fn paused_parts_resume() {
        let dir = tempfile::tempdir().unwrap();
        let Some(body) = clip(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let (addr, seen, gate) = site(body.clone()).await;
        let port = addr.port();
        crate::net::test_dns::set("pub-resume.captae.test", &["127.0.0.1"], true);
        let paths = Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open_server(Options { paths, sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner)).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        core.patch_settings(&serde_json::json!({"autoUpdate": false, "proxyMode": "none", "ffmpegPath": ff, "threads": 16})).unwrap();
        let url = format!("http://pub-resume.captae.test:{port}/gated.mp4");
        let plan = split(body.len() as u64, 8);

        // 闸门关着：第一路下完，别的每路只来了 1000 个字节就停住。等标记里记下这个样子
        let id = core.add(AddRequest { url, ..Default::default() }).unwrap().id;
        let mut mark: Option<(PathBuf, Mark)> = None;
        for _ in 0..200 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            let Some(target) = core.job(id).and_then(|j| j.path) else { continue };
            let Some(m) = std::fs::read(mark_path(&target)).ok().and_then(|b| serde_json::from_slice::<Mark>(&b).ok()) else { continue };
            if m.parts.as_ref().is_some_and(|p| p[0].got == p[0].len() && p[1..].iter().all(|x| x.got == 1000)) {
                mark = Some((target, m));
                break;
            }
        }
        let (target, mark) = mark.expect("10 秒内标记里该记下各路下到了哪");
        assert_eq!(mark.parts.as_ref().unwrap().len(), plan.len());
        assert_eq!(std::fs::metadata(&target).unwrap().len(), body.len() as u64, "文件已经占到整个大小");

        // 暂停、开闸、继续
        core.act(id, crate::JobAction::Pause).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(target.exists() && mark_path(&target).exists(), "暂停以后半成品和标记都留着");
        let before = seen.lock().unwrap().len();
        gate.send_replace(true);
        core.act(id, crate::JobAction::Resume).unwrap();
        let j = wait_job(&core, id).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert_eq!(j.path.as_deref(), Some(target.as_path()), "接着下的是同一个文件");
        assert_eq!(std::fs::read(&target).unwrap(), body);
        assert!(!mark_path(&target).exists());
        let after: Vec<String> = seen.lock().unwrap()[before..].iter().map(|x| x.1.clone()).filter(|r| !r.is_empty()).collect();
        // 第一路没再要，也没重新问 bytes=0-0；别的每一路从它的第 1000 个字节接着要
        assert!(!after.iter().any(|r| r.starts_with("bytes=0-")), "{after:?}");
        let mut want: Vec<String> = plan[1..].iter().map(|p| format!("bytes={}-{}", p.from + 1000, p.to)).collect();
        let mut got = after.clone();
        want.sort();
        got.sort();
        assert_eq!(got, want);
    }

    // ---------------- 设置里打开了「直链用 Captae 自己的下载器」（ownDirect）

    /// 分出来的两边一路接一路，不重不漏；剩得不多的不分
    #[test]
    fn slow_lanes_are_relieved() {
        let lanes = vec![Lane::new(&Part { from: 0, to: PART_MIN - 1, got: PART_MIN }), Lane::new(&Part { from: PART_MIN, to: PART_MIN * 9 - 1, got: PART_MIN * 2 })];
        let new = take_over(&lanes).unwrap();
        assert_eq!(lanes[1].part(), Part { from: PART_MIN, to: PART_MIN * 6 - 1, got: PART_MIN * 2 });
        assert_eq!(new.part(), Part { from: PART_MIN * 6, to: PART_MIN * 9 - 1, got: 0 });
        assert!(take_over(&[Lane::new(&Part { from: 0, to: PART_MIN * 2 - 2, got: 0 })]).is_none());
        // 有一路慢得多：剩得比别人少也先分它的，而且分走大部分
        let lane = |from: u64, rate: u64| {
            let l = Lane::new(&Part { from, to: from + PART_MIN * 4 - 1, got: 0 });
            *l.began.lock().unwrap() = Some((Instant::now() - Duration::from_secs(10), 0, Instant::now()));
            l.got.store(rate * 10, Ordering::SeqCst);
            l
        };
        let two = [lane(0, PART_MIN / 10), lane(PART_MIN * 4, PART_MIN / 100)];
        let fast = two[0].left();
        let new = take_over(&two).unwrap();
        assert!(two[0].left() == fast && new.to() == two[1].from + PART_MIN * 4 - 1);
        assert!(new.len() > two[1].left() * 4, "{:?} {:?}", new.part(), two[1].part());
        // 连上了一直不来数据的：整个换一个连接要，原来的停掉
        two[1].began.lock().unwrap().as_mut().unwrap().2 -= Duration::from_secs(4);
        let (from, to) = (two[1].from + two[1].got(), two[1].to());
        let new = take_over(&two).unwrap();
        assert_eq!((new.part(), new.again, two[1].left()), (Part { from, to, got: 0 }, 1, 0));
        // 手上那一块写完会超出挪过的结尾一点：不多算
        lanes[1].got.store(PART_MIN * 7, Ordering::SeqCst);
        assert_eq!((lanes[1].left(), lanes[1].part().got), (0, PART_MIN * 5));
    }

    /// 对着本机的小网站用桌面端的 `Core` 下。aria2c 指到一个没有的位置：真交给了它就会失败
    async fn desk(dir: &Path, threads: u32) -> Core {
        let paths = Paths::portable(&dir.join("home"));
        paths.ensure().unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let ff = crate::tools::which("ffmpeg").unwrap().display().to_string();
        core.patch_settings(&serde_json::json!({"autoUpdate": false, "proxyMode": "none", "ffmpegPath": ff, "aria2Path": "/nonexistent/captae-test/aria2c", "threads": threads, "ownDirect": true})).unwrap();
        core
    }

    /// 网站最多让同时开 3 个连接，第一路还特别慢：少开几路接着下，已经下到的不重来；先下完的帮慢的那一路分担。文件一个字节不差
    #[tokio::test]
    async fn own_downloader_adapts_to_the_server() {
        use axum::body::Body;
        use axum::http::{header, HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        let dir = tempfile::tempdir().unwrap();
        let Some(body) = clip(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let (data, n) = (Arc::new(body.clone()), body.len());
        // 要过的范围、正开着几个、最多同时开过几个
        let seen: Arc<Mutex<Vec<(usize, usize)>>> = Arc::default();
        let open = Arc::new(AtomicU64::new(0));
        struct Close(Arc<AtomicU64>);
        impl Drop for Close {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let (log, live) = (seen.clone(), open.clone());
        let flaky = Arc::new(AtomicU64::new(0));
        let app = axum::Router::new().fallback(move |h: HeaderMap| {
            let (data, log, live, flaky) = (data.clone(), log.clone(), live.clone(), flaky.clone());
            async move {
                let r = h.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")).and_then(|v| v.split_once('-')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?.min(n - 1))));
                let Some((a, b)) = r else { return ([(header::CONTENT_TYPE, "video/mp4")], data.as_ref().clone()).into_response() };
                let guard = Close(live.clone());
                if live.fetch_add(1, Ordering::SeqCst) >= 3 {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
                // 网关偶尔出错：过一会儿再要就好了
                if a > n / 2 && flaky.fetch_add(1, Ordering::SeqCst) == 0 {
                    return StatusCode::BAD_GATEWAY.into_response();
                }
                log.lock().unwrap().push((a, b));
                let slow = a == 0 && b > 0;
                let chunks = futures_util::stream::unfold((a, guard), move |(at, g)| {
                    let data = data.clone();
                    async move {
                        if at > b {
                            return None;
                        }
                        tokio::time::sleep(Duration::from_millis(if slow { 60 } else { 2 })).await;
                        let end = (at + 2048).min(b + 1);
                        Some((Ok::<_, std::io::Error>(data[at..end].to_vec()), (end, g)))
                    }
                });
                let head = [(header::CONTENT_TYPE, "video/mp4".to_string()), (header::ETAG, "\"v1\"".to_string()), (header::CONTENT_RANGE, format!("bytes {a}-{b}/{n}")), (header::CONTENT_LENGTH, (b - a + 1).to_string())];
                (StatusCode::PARTIAL_CONTENT, head, Body::from_stream(chunks)).into_response()
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        let core = desk(dir.path(), 8).await;
        let j = run_job(&core, format!("http://127.0.0.1:{port}/a.mp4")).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.fail, j.log);
        assert!(std::fs::read(j.path.as_ref().unwrap()).unwrap() == body, "下到的文件和原来的不一样");
        assert!(!mark_path(j.path.as_ref().unwrap()).exists());
        assert!(j.log.iter().any(|l| l.1.contains("路接着下")), "{:?}", j.log);
        // 慢的那一路后面的一半让别的路分走了：有从它中间开始要的
        let first = split(n as u64, 8)[0];
        let seen = seen.lock().unwrap();
        assert!(seen.iter().any(|(a, _)| *a > 0 && (*a as u64) < first.to), "{first:?} {seen:?}");
        // 服务器没收到过不带范围的请求，说明没有退回去从头下
        assert!(!j.log.iter().any(|l| l.1.contains("从头下")), "{:?}", j.log);
    }

    /// 开关打开以后：直链不再用 aria2c；aria2c 下到一半的还归 aria2c，写给 aria2 的高级参数也归它；关上就和原来一样
    #[tokio::test]
    async fn switch_decides_who_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let Some(body) = clip(dir.path()) else {
            eprintln!("没有 ffmpeg（或者不带 libx264），跳过");
            return;
        };
        let (addr, _, _gate) = site(body.clone()).await;
        let url = |n: &str| format!("http://127.0.0.1:{}/{n}", addr.port());
        let core = desk(dir.path(), 16).await;
        for name in ["ranged.mp4", "plain.mp4", "flaky.mp4", "picky.mp4"] {
            let j = run_job(&core, url(name)).await;
            assert_eq!(j.state, JobState::Done, "{name} {:?} {:?}", j.fail, j.log);
            assert!(std::fs::read(j.path.as_ref().unwrap()).unwrap() == body, "{name}");
        }
        let tool = |j: &crate::Job| j.state == JobState::Failed && j.fail.as_ref().is_some_and(|f| f.code == crate::errors::ErrorCode::Tool);
        let id = core.add(AddRequest { url: url("ranged.mp4?raw"), raw_args: Some(vec!["--max-tries=1".into()]), ..Default::default() }).unwrap().id;
        let j = wait_job(&core, id).await;
        assert!(tool(&j), "带着 aria2 的参数：{:?} {:?}", j.fail, j.log);
        core.patch_settings(&serde_json::json!({"ownDirect": false})).unwrap();
        let j = run_job(&core, url("ranged.mp4?off")).await;
        assert!(tool(&j), "关着：{:?} {:?}", j.fail, j.log);
    }
}
