//! 微信视频号的分享链接（`weixin.qq.com/sph/…`，2026-11-30，第 9 批）：借用户在 Captae 里登录的腾讯元宝解析。
//!
//! 1. `yuanbao.tencent.com/api/weixin/get_parse_result`（带元宝的登录状态，hy_token）：分享链接换出 `playable_url`，里面有 token 和 eid。
//! 2. `channels.weixin.qq.com/finder-preview/api/feed/get_feed_info`（不用登录，带 token、eid）。回复有两种样子：
//!    - 2026-12 起实测到的：`data.feedInfo` 里直接给 `h264VideoInfo.videoUrl`、`h265VideoInfo.videoUrl`（带好 token 和 X-snsvideoflag），
//!      没有 decodeKey，文件没加密。取 H.264 那个。
//!    - 原来按 sdown、ltaoo 写的：`data.object.objectDesc.media[0]` 里是视频地址 `url` + `urlToken`、解密种子 `decodeKey`、
//!      各档 `spec`（`fileFormat`、宽高、`levelOrder`）。按 `levelOrder` 选能拿到的最高一档（正数越小越高；标称码率不可靠，
//!      见 work/channels/RESEARCH.md 第 1 节），地址后面加 `X-snsvideoflag=<fileFormat>`。
//! 3. 下载走直链（queue.rs 的 run_channels）；有 decodeKey 时下完、入库之前用 ISAAC64 解开开头 128KB（isaac64.rs），没有就只核对开头是不是 ftyp。
//!
//! 只发登录状态和普通的请求头，不冒充别人的设备标识（ltaoo 的写法里写死了一串，不抄）。元宝的接口是内部接口，随时可能改：
//! 回来的样子对不上时报「元宝的解析方式变了，暂时下不了」，不归成「未知」。同一时间只解析一条，两次之间至少隔 20 秒（元宝账号有被封的先例）。
//! 做法参考 sdown（AGPL）、ltaoo（MIT + Commons Clause）的说明和接口格式，代码没有抄。

use crate::errors::{ErrorCode, Failure};
use crate::tr;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

const PARSE_API: &str = "https://yuanbao.tencent.com/api/weixin/get_parse_result";
const FEED_API: &str = "https://channels.weixin.qq.com/finder-preview/api/feed/get_feed_info";
/// 两次解析之间至少隔多久
const GAP: Duration = Duration::from_secs(20);

/// 分享链接：`https://weixin.qq.com/sph/<编号>`
pub fn is_share(url: &str) -> bool {
    url::Url::parse(url.trim()).is_ok_and(|u| u.host_str().is_some_and(|h| h.eq_ignore_ascii_case("weixin.qq.com")) && u.path().starts_with("/sph/") && u.path().len() > 5)
}

/// 解析出来的一条视频号视频
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Video {
    pub title: String,
    pub author: Option<String>,
    pub cover: Option<String>,
    /// 下载地址（已经拼好 urlToken、选好的那一档）
    pub url: String,
    /// 解密种子（decodeKey，十进制）；没有表示没加密
    pub decode_key: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    /// 选的是哪一档（fileFormat，给日志看）
    pub spec: Option<String>,
}

fn s<'a>(v: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, k| v.get(*k))?.as_str().filter(|x| !x.is_empty())
}

fn n(v: &Value, path: &[&str]) -> Option<i64> {
    let x = path.iter().try_fold(v, |v, k| v.get(*k))?;
    x.as_i64().or_else(|| x.as_str().and_then(|t| t.trim().parse().ok()))
}

/// 元宝的接口变了（回来的样子对不上）
fn changed(raw: impl Into<String>) -> Failure {
    Failure::new(ErrorCode::Unavailable, tr!("元宝的解析方式变了，暂时下不了微信视频号"), raw)
}

/// 要登录元宝（没登录、登录过期）。site 写元宝：界面上的按钮是「登录腾讯元宝」
pub fn need_login(url: &str, raw: impl Into<String>) -> Failure {
    let mut f = crate::errors::by_code(ErrorCode::NeedLogin, url, raw.into());
    f.message = tr!("下载微信视频号要先在 Captae 里登录腾讯元宝");
    f.site = Some("腾讯元宝".to_string());
    f
}

/// get_parse_result 的回复 → (token, eid, 标题, 作者, 封面)
pub fn parse_result(v: &Value) -> Result<(String, String, Option<String>, Option<String>, Option<String>), Failure> {
    if let Some(code) = n(v, &["code"]).filter(|c| *c != 0) {
        let raw = format!("yuanbao get_parse_result code {code}: {}", s(v, &["msg"]).unwrap_or(""));
        return Err(match s(v, &["msg"]) {
            Some(msg) => Failure::new(ErrorCode::Unavailable, tr!("元宝说：{reason}", reason = msg), raw),
            None => changed(raw),
        });
    }
    let playable = s(v, &["data", "playable_url"]).ok_or_else(|| changed(format!("yuanbao get_parse_result: no playable_url: {}", short(v))))?;
    let u = url::Url::parse(playable).map_err(|_| changed(format!("yuanbao playable_url: {playable}")))?;
    let q = |k: &str| u.query_pairs().find(|(x, _)| x == k).map(|(_, v)| v.to_string()).filter(|x| !x.is_empty());
    let token = q("token").ok_or_else(|| changed("yuanbao playable_url has no token"))?;
    let eid = q("eid").or_else(|| s(v, &["data", "wx_export_id"]).map(str::to_string)).ok_or_else(|| changed("yuanbao playable_url has no eid"))?;
    Ok((token, eid, s(v, &["data", "desc"]).map(str::to_string), s(v, &["data", "author"]).map(str::to_string), s(v, &["data", "cover_url"]).map(str::to_string)))
}

/// 视频地址拼上 urlToken（它本身是「&token=…」这样的一段）
fn join_token(url: &str, token: &str) -> String {
    let t = token.trim().trim_start_matches(['&', '?']);
    if t.is_empty() || url.contains(t) {
        return url.to_string();
    }
    format!("{url}{}{t}", if url.contains('?') { '&' } else { '?' })
}

/// 各档里选最好的那一档：levelOrder 正数越小越高（没有 levelOrder 的排在后面，再按高度）
fn pick_spec(specs: &[Value]) -> Option<&Value> {
    specs.iter().filter(|x| s(x, &["fileFormat"]).is_some()).min_by_key(|x| {
        let lo = n(x, &["levelOrder"]).filter(|l| *l > 0).unwrap_or(i64::MAX);
        (lo, -n(x, &["height"]).unwrap_or(0))
    })
}

/// 4 是视频；2 是图文、9 是直播，说清楚（别的不认识的照常往下走）
fn media_type_ok(t: Option<i64>) -> Result<(), Failure> {
    match t {
        Some(2) => Err(Failure::new(ErrorCode::Unsupported, tr!("这条视频号是图文，现在只能下视频"), "get_feed_info mediaType 2")),
        Some(9) => Err(Failure::new(ErrorCode::Unsupported, tr!("这是视频号直播，下不了"), "get_feed_info mediaType 9")),
        _ => Ok(()),
    }
}

/// get_feed_info 的回复 → 视频（新旧两种样子都认）
pub fn parse_feed(v: &Value, fallback_title: Option<&str>, fallback_author: Option<&str>, cover: Option<&str>) -> Result<Video, Failure> {
    if let Some(e) = n(v, &["errCode"]).filter(|c| *c != 0) {
        let title = s(v, &["data", "errMsg", "title"]).or_else(|| s(v, &["errMsg"])).unwrap_or("");
        // 「此内容暂时无法播放」这类：视频本身看不了
        if !title.is_empty() {
            return Err(Failure::new(ErrorCode::Unavailable, tr!("视频号说：{reason}", reason = title), format!("get_feed_info errCode {e}: {title}")));
        }
        return Err(changed(format!("get_feed_info errCode {e}")));
    }
    let first_line = |t: &str| t.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(80).collect::<String>());
    // 2026-12 起的样子（12-02 和维护者一起用真元宝实测看到的）：`data.feedInfo` 里直接给 H.264、H.265 两个地址（已经带好 token、X-snsvideoflag），
    // 没有 decodeKey、没有各档列表，下回来的文件开头就是 ftyp（没加密）。挑 H.264（剪辑软件、老电脑都能放）
    if let Some(feed) = v.get("data").and_then(|d| d.get("feedInfo")).filter(|_| v["data"].get("object").is_none()) {
        media_type_ok(n(feed, &["mediaType"]))?;
        let url = s(feed, &["h264VideoInfo", "videoUrl"]).or_else(|| s(feed, &["videoUrl"])).or_else(|| s(feed, &["h265VideoInfo", "videoUrl"])).ok_or_else(|| changed(format!("get_feed_info: feedInfo has no videoUrl: {}", short(v))))?;
        let spec = url::Url::parse(url).ok().and_then(|u| u.query_pairs().find(|(k, _)| k == "X-snsvideoflag").map(|(_, x)| x.to_string()));
        let title = s(feed, &["description"]).and_then(first_line).or_else(|| fallback_title.and_then(first_line)).unwrap_or_else(|| tr!("微信视频号的视频"));
        let author = s(v, &["data", "authorInfo", "nickname"]).or(fallback_author).map(str::to_string);
        let cover = cover.or_else(|| s(feed, &["coverUrl"])).map(str::to_string);
        return Ok(Video { title, author, cover, url: url.to_string(), decode_key: None, width: None, height: None, duration: None, spec });
    }
    let obj = v.get("data").and_then(|d| d.get("object")).ok_or_else(|| changed(format!("get_feed_info: no data.object or data.feedInfo: {}", short(v))))?;
    let desc = obj.get("objectDesc").ok_or_else(|| changed("get_feed_info: no objectDesc"))?;
    media_type_ok(n(desc, &["mediaType"]))?;
    let media = desc.get("media").and_then(Value::as_array).and_then(|m| m.first()).ok_or_else(|| changed("get_feed_info: no media"))?;
    let base = s(media, &["url"]).ok_or_else(|| changed("get_feed_info: media has no url"))?;
    let mut url = join_token(base, s(media, &["urlToken"]).unwrap_or(""));
    let specs: Vec<Value> = media.get("spec").and_then(Value::as_array).cloned().unwrap_or_default();
    let best = pick_spec(&specs);
    let spec = best.and_then(|b| s(b, &["fileFormat"])).map(str::to_string);
    if let Some(f) = &spec {
        if !url.contains("X-snsvideoflag=") {
            url = format!("{url}{}X-snsvideoflag={f}", if url.contains('?') { '&' } else { '?' });
        }
    }
    let decode_key = s(media, &["decodeKey"]).and_then(|k| k.trim().parse::<u64>().ok()).or_else(|| media.get("decodeKey").and_then(Value::as_u64)).filter(|k| *k != 0);
    let title = s(desc, &["description"]).and_then(first_line).or_else(|| fallback_title.and_then(first_line)).unwrap_or_else(|| tr!("微信视频号的视频"));
    let author = s(obj, &["contact", "nickname"]).or_else(|| s(obj, &["nickname"])).or(fallback_author).map(str::to_string);
    let dim = |k: &str| best.and_then(|b| n(b, &[k])).or_else(|| n(media, &[k])).and_then(|x| u32::try_from(x).ok()).filter(|x| *x > 0);
    let duration = best.and_then(|b| n(b, &["durationMs"])).or_else(|| n(media, &["videoPlayLen"]).map(|x| x * 1000)).filter(|x| *x > 0).map(|x| x as f64 / 1000.0);
    Ok(Video { title, author, cover: cover.map(str::to_string).or_else(|| s(media, &["coverUrl"]).map(str::to_string)), url, decode_key, width: dim("width"), height: dim("height"), duration, spec })
}

/// 两个视频地址是不是同一个文件：同一个地址、同一个 encfilekey、同一档（X-snsvideoflag）。token 这类会变的参数不算。
/// 没有 encfilekey 的分不清，算不是（重下）
pub fn same_file(a: &str, b: &str) -> bool {
    fn key(u: &str) -> Option<(String, Vec<(String, String)>)> {
        let u = url::Url::parse(u).ok()?;
        let mut q: Vec<(String, String)> = u.query_pairs().filter(|(k, _)| k == "encfilekey" || k.eq_ignore_ascii_case("X-snsvideoflag")).map(|(k, v)| (k.to_ascii_lowercase(), v.to_string())).collect();
        q.sort();
        q.iter().any(|(k, _)| k == "encfilekey").then(|| (format!("{}{}", u.host_str().unwrap_or(""), u.path()), q))
    }
    matches!((key(a), key(b)), (Some(x), Some(y)) if x == y)
}

/// 视频地址只认 https、qq.com 的（回来的样子不对时不去下别处的东西）
fn video_host_ok(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| h == "qq.com" || h.ends_with(".qq.com")))
}

/// 调试版的测试开关：CAPTAE_TEST_CHANNELS_ORIGIN=http://127.0.0.1:端口（只认本机）。
/// 正式版编译不进去，永远是 None（打包检查会查程序里有没有 CAPTAE_TEST_ 这类字样；0.5.0 发版前 Windows 打包检查拦下来过）
#[cfg(debug_assertions)]
fn test_origin() -> Option<String> {
    let o = std::env::var("CAPTAE_TEST_CHANNELS_ORIGIN").ok()?;
    let u = url::Url::parse(&o).ok()?;
    (u.scheme() == "http" && u.host_str() == Some("127.0.0.1") && u.port().is_some() && u.path() == "/").then(|| o.trim_end_matches('/').to_string())
}
#[cfg(not(debug_assertions))]
fn test_origin() -> Option<String> {
    None
}

/// HTTP 状态码不对：401 / 403 要登录（只有元宝那一步），429 太频繁，5xx 对方出错，别的算接口变了
fn bad_status(status: reqwest::StatusCode, share_url: &str, what: &str, login: bool) -> Option<Failure> {
    let raw = format!("{what} HTTP {status}");
    match status.as_u16() {
        200..=299 => None,
        401 | 403 if login => Some(need_login(share_url, raw)),
        429 => Some(crate::errors::by_code(ErrorCode::RateLimited, share_url, raw)),
        500..=599 => Some(crate::errors::by_code(ErrorCode::Network, share_url, raw)),
        _ => Some(changed(raw)),
    }
}

fn short(v: &Value) -> String {
    v.to_string().chars().take(200).collect()
}

/// 上次解析是什么时候（同一时间只解析一条：拿着这把锁等到隔够 GAP）
static LAST: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);

/// 解析一条分享链接。jar：元宝的登录状态。note：给任务写一句说明（要等多久）
pub async fn resolve(http: &reqwest::Client, share_url: &str, jar: &crate::login::Jar, note: &(dyn Fn(String) + Send + Sync)) -> Result<Video, Failure> {
    // 实测用：CAPTAE_TEST_CHANNELS_ORIGIN=http://127.0.0.1:端口 时，两个接口都改到本机的测试服务上（不用登录元宝就能把整条走一遍），也不等 20 秒
    let test = test_origin();
    let (parse_api, feed_api, gap) = match &test {
        Some(o) => (format!("{o}/api/weixin/get_parse_result"), format!("{o}/finder-preview/api/feed/get_feed_info"), Duration::ZERO),
        None => (PARSE_API.to_string(), FEED_API.to_string(), GAP),
    };
    // 测试时只发假的登录状态，不把真的发到本机
    let cookie = match &test {
        Some(_) => "hy_token=test".to_string(),
        None => jar.header_for(PARSE_API).filter(|c| c.contains("hy_token=")).ok_or_else(|| need_login(share_url, "wechat channels: not signed in to yuanbao in Captae"))?,
    };
    let mut last = match LAST.try_lock() {
        Ok(g) => g,
        Err(_) => {
            note(tr!("前面还有一条视频号在解析，等它好了再解析这条"));
            LAST.lock().await
        }
    };
    if let Some(t) = *last {
        let wait = gap.saturating_sub(t.elapsed());
        if !wait.is_zero() {
            note(tr!("视频号解析得慢一点（元宝账号有被封的先例），等 {n} 秒", n = wait.as_secs().max(1)));
            tokio::time::sleep(wait).await;
        }
    }
    *last = Some(Instant::now());
    let net = |e: String| crate::errors::by_code(ErrorCode::Network, share_url, e);
    let body = serde_json::json!({"type": "video_channel_url", "url": share_url, "scene": 1});
    // 超时算上读回复（RequestBuilder::timeout 管到读完）
    let r = http
        .post(&parse_api)
        .timeout(Duration::from_secs(20))
        .header("Accept", "application/json, text/plain, */*")
        .header("Content-Type", "application/json")
        .header("Origin", "https://yuanbao.tencent.com")
        .header("Referer", "https://yuanbao.tencent.com/")
        .header("Cookie", cookie)
        .json(&body)
        .send()
        .await
        .map_err(|e| net(format!("yuanbao get_parse_result: {e}")))?;
    let status = r.status();
    if let Some(f) = bad_status(status, share_url, "yuanbao get_parse_result", true) {
        return Err(f);
    }
    let v: Value = r.json().await.map_err(|e| if e.is_timeout() { net(format!("yuanbao get_parse_result: {e}")) } else { changed(format!("yuanbao get_parse_result HTTP {status}: not JSON: {e}")) })?;
    // 登录过期：元宝回的是 code 401 / 「未登录」这类
    if n(&v, &["code"]).is_some_and(|c| c == 401 || c == 403) || s(&v, &["msg"]).is_some_and(|m| m.contains("登录") || m.to_ascii_lowercase().contains("login")) {
        return Err(need_login(share_url, format!("yuanbao get_parse_result: {}", short(&v))));
    }
    let (token, eid, desc, author, cover) = parse_result(&v)?;
    let rid = format!("{:x}-{:x}", crate::util::now_ms(), rand::random::<u32>());
    let api = format!("{feed_api}?_rid={rid}&_pageUrl=https:%2F%2Fchannels.weixin.qq.com%2Ffinder-preview%2Fpages%2Ffeed");
    let referer = format!(
        "https://channels.weixin.qq.com/finder-preview/pages/feed?entry_card_type=48&comment_scene=39&appid=0&token={}&entry_scene=0&eid={}",
        url::form_urlencoded::byte_serialize(token.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(eid.as_bytes()).collect::<String>()
    );
    let fb = serde_json::json!({"baseReq": {"generalToken": token}, "exportId": eid});
    let r = http
        .post(&api)
        .timeout(Duration::from_secs(20))
        .header("Accept", "application/json, text/plain, */*")
        .header("Content-Type", "application/json")
        .header("Origin", "https://channels.weixin.qq.com")
        .header("Referer", referer)
        .json(&fb)
        .send()
        .await
        .map_err(|e| net(format!("get_feed_info: {e}")))?;
    let status = r.status();
    if let Some(f) = bad_status(status, share_url, "get_feed_info", false) {
        return Err(f);
    }
    let v: Value = r.json().await.map_err(|e| if e.is_timeout() { net(format!("get_feed_info: {e}")) } else { changed(format!("get_feed_info HTTP {status}: not JSON: {e}")) })?;
    let video = parse_feed(&v, desc.as_deref(), author.as_deref(), cover.as_deref())?;
    if test.is_none() && !video_host_ok(&video.url) {
        return Err(changed(format!("get_feed_info: unexpected video url host: {}", url::Url::parse(&video.url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default())));
    }
    Ok(video)
}

/// 微信视频号的站点模块
pub struct Channels;

impl crate::sites::Site for Channels {
    fn key(&self) -> &'static str {
        "channels"
    }

    /// 分享链接，和拿不到视频的网页版地址（后者在这里说清楚「只认分享出来的链接」）
    fn matches(&self, url: &str) -> bool {
        crate::errors::is_wechat_channels(url)
    }

    fn login(&self) -> crate::sites::Login {
        crate::sites::Login::Required("腾讯元宝")
    }

    /// 分享链接原样交给元宝
    fn raw(&self) -> bool {
        true
    }

    fn probe<'a>(&'a self, cx: &'a crate::sites::Cx<'a>, url: &'a str) -> futures_util::future::BoxFuture<'a, Option<Result<crate::engine::ytdlp::Probed, Failure>>> {
        Box::pin(async move {
            // 网页版地址拿不到视频
            if !is_share(url) {
                return Some(Err(crate::errors::wechat_channels(url)));
            }
            // 借 Captae 里登录的腾讯元宝解析（任务带的就是元宝的登录状态，login::site_of）
            let jar = cx.req.auth.map(|a| a.jar()).unwrap_or_else(|| crate::login::Auth::default().jar());
            Some(resolve(cx.http, url, &jar, cx.req.note).await.map(crate::engine::ytdlp::Probed::Channels))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn share_links() {
        assert!(is_share("https://weixin.qq.com/sph/AdaU8QsrjC"));
        assert!(!is_share("https://weixin.qq.com/sph/"));
        assert!(!is_share("https://channels.weixin.qq.com/web/pages/feed?oid=1"));
        assert!(!is_share("https://example.com/sph/AdaU8QsrjC"));
    }

    #[test]
    fn parse_result_gives_token_and_eid() {
        let v = json!({"code": 0, "msg": "", "data": {"wx_export_id": "export/AAA", "desc": "海边日落", "author": "摄影师小明", "cover_url": "https://c/1.jpg",
            "playable_url": "https://channels.weixin.qq.com/finder-preview/pages/feed?token=TOK%2B1&eid=export%2FAAA&entry_scene=0"}});
        let (t, e, d, a, c) = parse_result(&v).unwrap();
        assert_eq!((t.as_str(), e.as_str()), ("TOK+1", "export/AAA"));
        assert_eq!((d.as_deref(), a.as_deref(), c.as_deref()), (Some("海边日落"), Some("摄影师小明"), Some("https://c/1.jpg")));
        // 接口变了：说清楚，不是「未知」
        let f = parse_result(&json!({"code": 0, "data": {}})).unwrap_err();
        assert_eq!(f.code, ErrorCode::Unavailable);
        assert!(f.message.contains("元宝"));
        assert_eq!(parse_result(&json!({"code": 5001, "msg": "x"})).unwrap_err().code, ErrorCode::Unavailable);
    }

    fn feed() -> Value {
        json!({"errCode": 0, "data": {"object": {"contact": {"nickname": "摄影师小明"}, "objectDesc": {"description": "夕阳下的海边延时摄影 #延时\n第二行", "media": [{
            "url": "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&a=1", "urlToken": "&token=xyz999", "decodeKey": "384920184729",
            "spec": [
                {"fileFormat": "xWT112", "width": 720, "height": 1280, "levelOrder": 3, "durationMs": 15000},
                {"fileFormat": "xWT111", "width": 1080, "height": 1920, "levelOrder": 1, "durationMs": 15000},
                {"fileFormat": "xWR113", "width": 1080, "height": 1920, "levelOrder": 0}
            ]}]}}}})
    }

    #[test]
    fn feed_to_video() {
        let v = parse_feed(&feed(), None, None, None).unwrap();
        assert_eq!(v.title, "夕阳下的海边延时摄影 #延时");
        assert_eq!(v.author.as_deref(), Some("摄影师小明"));
        // levelOrder 1 最好（0 不算），拼上 token 和 X-snsvideoflag
        assert_eq!(v.spec.as_deref(), Some("xWT111"));
        assert_eq!(v.url, "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&a=1&token=xyz999&X-snsvideoflag=xWT111");
        assert_eq!(v.decode_key, Some(384920184729));
        assert_eq!((v.width, v.height, v.duration), (Some(1080), Some(1920), Some(15.0)));
        // 没加密、没有档位
        let mut f = feed();
        f["data"]["object"]["objectDesc"]["media"][0]["decodeKey"] = json!("");
        f["data"]["object"]["objectDesc"]["media"][0]["spec"] = json!([]);
        let v = parse_feed(&f, Some("备用标题"), None, None).unwrap();
        assert_eq!(v.decode_key, None);
        assert!(!v.url.contains("X-snsvideoflag"));
        // 「此内容暂时无法播放」：视频本身看不了
        let e = parse_feed(&json!({"errCode": -1, "data": {"errMsg": {"title": "此内容暂时无法播放"}}}), None, None, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::Unavailable);
        assert!(e.message.contains("此内容暂时无法播放"));
        // 样子不对：接口变了
        assert!(parse_feed(&json!({"errCode": 0, "data": {}}), None, None, None).unwrap_err().message.contains("元宝"));
    }

    #[test]
    fn feed_kinds_and_titles() {
        // 图文、直播：说清楚
        let mut f = feed();
        f["data"]["object"]["objectDesc"]["mediaType"] = json!(2);
        assert!(parse_feed(&f, None, None, None).unwrap_err().message.contains("图文"));
        f["data"]["object"]["objectDesc"]["mediaType"] = json!(9);
        assert!(parse_feed(&f, None, None, None).unwrap_err().message.contains("直播"));
        f["data"]["object"]["objectDesc"]["mediaType"] = json!(4);
        assert!(parse_feed(&f, None, None, None).is_ok());
        // 标题取第一个非空行；说明是空的用元宝给的
        f["data"]["object"]["objectDesc"]["description"] = json!("\n  \n 第二行才是标题 \n第三行");
        assert_eq!(parse_feed(&f, None, None, None).unwrap().title, "第二行才是标题");
        f["data"]["object"]["objectDesc"]["description"] = json!("");
        assert_eq!(parse_feed(&f, Some("\n元宝给的标题"), None, None).unwrap().title, "元宝给的标题");
        // 视频地址没有问号：X-snsvideoflag 用 ? 接
        f["data"]["object"]["objectDesc"]["media"][0]["url"] = json!("https://finder.video.qq.com/251/20302/stodownload");
        f["data"]["object"]["objectDesc"]["media"][0]["urlToken"] = json!("");
        assert_eq!(parse_feed(&f, None, None, None).unwrap().url, "https://finder.video.qq.com/251/20302/stodownload?X-snsvideoflag=xWT111");
        // code 不是 0 时元宝说了原因：照说
        let e = parse_result(&json!({"code": 1001, "msg": "该视频暂不支持解析"})).unwrap_err();
        assert!(e.message.contains("该视频暂不支持解析"));
    }

    /// 2026-12 起实测到的回复（work/channels/probe/real-1202/，这里换成假的 token）：data.feedInfo、两个现成的地址、没有 decodeKey
    #[test]
    fn feed_info_shape() {
        let h264 = "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&token=t1&bizid=1023&idx=1&X-snsvideoflag=xWR113&sign=s1";
        let h265 = "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&token=t1&bizid=1023&idx=1&X-snsvideoflag=xWT158&sign=s2";
        let mut f = json!({"errCode": 0, "errMsg": "", "data": {
            "authorInfo": {"nickname": "作者甲", "headImgUrl": "https://wx.qlogo.cn/x"},
            "feedInfo": {"videoUrl": h264, "description": "打造一家公司\n#话题", "mediaType": 4,
                "h264VideoInfo": {"videoUrl": h264}, "h265VideoInfo": {"videoUrl": h265}, "coverUrl": "https://finder.video.qq.com/cover"},
            "errMsg": {"type": 0}}});
        let v = parse_feed(&f, Some("元宝的标题"), Some("元宝的作者"), None).unwrap();
        assert_eq!(v.url, h264);
        assert_eq!(v.decode_key, None);
        assert_eq!(v.spec.as_deref(), Some("xWR113"));
        assert_eq!(v.title, "打造一家公司");
        assert_eq!(v.author.as_deref(), Some("作者甲"));
        assert_eq!(v.cover.as_deref(), Some("https://finder.video.qq.com/cover"));
        assert!(video_host_ok(&v.url));
        // 元宝给了封面就用元宝的；没有 H.264 时退到 videoUrl、再退到 H.265
        assert_eq!(parse_feed(&f, None, None, Some("https://y/cover")).unwrap().cover.as_deref(), Some("https://y/cover"));
        f["data"]["feedInfo"]["h264VideoInfo"] = json!({});
        assert_eq!(parse_feed(&f, None, None, None).unwrap().url, h264);
        f["data"]["feedInfo"]["videoUrl"] = json!("");
        assert_eq!(parse_feed(&f, None, None, None).unwrap().url, h265);
        // 一个地址都没有：报接口变了
        f["data"]["feedInfo"]["h265VideoInfo"] = json!({});
        assert!(parse_feed(&f, None, None, None).unwrap_err().message.contains("元宝的解析方式变了"));
        // 图文、直播照样说清楚
        f["data"]["feedInfo"]["mediaType"] = json!(2);
        assert!(parse_feed(&f, None, None, None).unwrap_err().message.contains("图文"));
        // 两种都没有
        assert!(parse_feed(&json!({"errCode": 0, "data": {"authorInfo": {}}}), None, None, None).unwrap_err().message.contains("元宝的解析方式变了"));
    }

    #[test]
    fn same_file_ignores_token() {
        let a = "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&token=t1&X-snsvideoflag=xWT111";
        assert!(same_file(a, "https://finder.video.qq.com/251/20302/stodownload?token=t2&encfilekey=abc&X-snsvideoflag=xWT111"));
        assert!(!same_file(a, "https://finder.video.qq.com/251/20302/stodownload?encfilekey=abc&token=t2&X-snsvideoflag=xWT112"));
        assert!(!same_file(a, "https://finder.video.qq.com/251/20302/stodownload?encfilekey=def&token=t1&X-snsvideoflag=xWT111"));
        assert!(!same_file("https://a.qq.com/x?token=1", "https://a.qq.com/x?token=1"));
    }

    #[test]
    fn video_hosts() {
        assert!(video_host_ok("https://finder.video.qq.com/251/x"));
        assert!(!video_host_ok("http://finder.video.qq.com/251/x"));
        assert!(!video_host_ok("https://evilqq.com/x"));
        assert!(!video_host_ok("https://qq.com.evil.com/x"));
    }

    #[test]
    fn token_join() {
        assert_eq!(join_token("https://a/b?x=1", "&token=t"), "https://a/b?x=1&token=t");
        assert_eq!(join_token("https://a/b", "token=t"), "https://a/b?token=t");
        assert_eq!(join_token("https://a/b?token=t", "&token=t"), "https://a/b?token=t");
    }

    /// 没登录元宝：要登录，按钮是元宝（不联网就报）
    #[tokio::test]
    async fn needs_yuanbao_login() {
        let jar = crate::login::Auth::default().jar();
        let f = resolve(&reqwest::Client::new(), "https://weixin.qq.com/sph/AdaU8QsrjC", &jar, &|_| {}).await.unwrap_err();
        assert_eq!(f.code, ErrorCode::NeedLogin);
        assert!(f.message.contains("元宝"));
    }
}
