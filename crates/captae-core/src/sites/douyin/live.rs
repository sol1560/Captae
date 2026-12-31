//! 抖音直播间：查有没有开播、拿直播流（yt-dlp 没有抖音直播的提取器，2026.12.12 报 Unsupported URL）。
//!
//! 直播间网页自己用的接口 `live.douyin.com/webcast/room/web/enter/?web_rid=<房间号>`，2026-12-30 实测：
//! - 不登录、不用签名，只要带 `ttwid` 这个 cookie（不带回 200 和空内容）。对 `live.douyin.com/` 发一次 HEAD 就给，能用一年；
//! - `data.data[0].status` 是 2 时在播，4 是下播了；`id_str` 是这一场的编号，每次开播都换；房间号（`web_rid`）跟着人，不变；
//! - 直播流在 `stream_url.live_core_sdk_data.pull_data.stream_data`（字符串里的 JSON），一档清晰度一条，HLS 和 FLV 都有，画面声音在一起。
//!
//! App 分享出来的链接（`v.douyin.com` 短链跳到 `webcast.amemv.com/douyin/webcast/reflow/<这一场的编号>?sec_user_id=…`）和个人主页里只有
//! 用户编号：用 [`rid_of_user`] 换成房间号，只有正在播的时候换得出来。

use super::{host_of, under};
use crate::engine::ytdlp::{info_from_json, Probed};
use crate::errors::{self, ErrorCode, Failure, Known};
use crate::sites::{Cx, Site};
use crate::tr;
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

const SITE: &str = "抖音";
const TIMEOUT: Duration = Duration::from_secs(20);
const QUERY: &str = "aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&enter_from=web_live&cookie_enabled=true&browser_language=zh-CN&browser_platform=MacIntel&browser_name=Chrome&browser_version=129.0.0.0";

fn segs(u: &url::Url) -> Vec<String> {
    u.path_segments().map(|s| s.filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

fn is_rid(s: &str) -> bool {
    (4..=24).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit())
}

/// 直播间链接里的房间号：`live.douyin.com/<房间号>`、`www.douyin.com/root/live/<房间号>`、`/follow/live/<房间号>`
pub fn rid(url: &str) -> Option<String> {
    let (h, u) = host_of(url)?;
    let p = segs(&u);
    let p: Vec<&str> = p.iter().map(String::as_str).collect();
    match p.as_slice() {
        [id, ..] if h == "live.douyin.com" && is_rid(id) => Some(id.to_string()),
        ["root" | "follow", "live", id, ..] | ["live", id, ..] if under(&h, "douyin.com") && is_rid(id) => Some(id.to_string()),
        _ => None,
    }
}

/// 链接里的用户编号：App 分享直播间的落地页、个人主页
pub fn user_of(url: &str) -> Option<String> {
    let (h, u) = host_of(url)?;
    let p = segs(&u);
    let id = if (under(&h, "amemv.com") || under(&h, "douyin.com") || under(&h, "iesdouyin.com")) && p.windows(2).any(|w| w[0] == "webcast" && w[1] == "reflow") {
        u.query_pairs().find(|(k, _)| k == "sec_user_id").map(|(_, v)| v.to_string())
    } else if under(&h, "douyin.com") && p.first().is_some_and(|x| x == "user") {
        p.get(1).cloned()
    } else {
        None
    };
    id.filter(|s| s.starts_with("MS4w") && s.len() < 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
}

/// 由这里读：直播间的链接，或者 App 分享直播间的落地页
pub fn is_link(url: &str) -> bool {
    rid(url).is_some() || (url.contains("/webcast/reflow/") && user_of(url).is_some())
}

pub fn room_url(rid: &str) -> String {
    format!("https://live.douyin.com/{rid}")
}

/// 一个直播间现在的样子
#[derive(Debug, Clone, Default)]
pub struct Room {
    /// 主播的名字
    pub name: String,
    pub avatar: Option<String>,
    /// 正在播的这一场；没在播是 None
    pub live: Option<Live>,
}

#[derive(Debug, Clone, Default)]
pub struct Live {
    /// 这一场的编号，每次开播都换
    pub id: String,
    pub title: String,
    pub cover: Option<String>,
    formats: Vec<Value>,
}

static TTWID: Mutex<Option<String>> = Mutex::new(None);

fn origin() -> String {
    crate::live::test_origin().unwrap_or_else(|| "https://live.douyin.com".into())
}

fn net(e: reqwest::Error) -> Failure {
    errors::from_anyhow(&anyhow::Error::new(e), "https://live.douyin.com/")
}

/// 访客的 `ttwid`。`fresh`：现有的不管用了，重新要一个
async fn ttwid(http: &reqwest::Client, fresh: bool) -> Result<String, Failure> {
    if let (false, Some(t)) = (fresh, TTWID.lock().unwrap().clone()) {
        return Ok(t);
    }
    // 首页有 1 MB，用 HEAD 只拿 cookie（状态码是 404，不要紧）
    let r = http.head(format!("{}/", origin())).timeout(TIMEOUT).send().await.map_err(net)?;
    let t = r
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| v.strip_prefix("ttwid=")?.split(';').next().map(str::to_string))
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Failure::new(ErrorCode::NeedVerify, tr!("抖音没有给访客标识，过一会儿再试"), "douyin live: no ttwid cookie"))?;
    *TTWID.lock().unwrap() = Some(t.clone());
    Ok(t)
}

/// 查一个直播间
pub async fn room(http: &reqwest::Client, rid: &str) -> Result<Room, Failure> {
    let api = format!("{}/webcast/room/web/enter/?{QUERY}&web_rid={rid}", origin());
    for fresh in [false, true] {
        let t = ttwid(http, fresh).await?;
        let r = http.get(&api).header("Referer", room_url(rid)).header("Cookie", format!("ttwid={t}")).timeout(TIMEOUT).send().await.map_err(net)?;
        let body = r.text().await.map_err(net)?;
        // ttwid 不认了：回 200、内容是空的
        if let Ok(v) = serde_json::from_str::<Value>(&body) {
            return room_of(&v, rid);
        }
    }
    Err(Failure::new(ErrorCode::NeedVerify, tr!("抖音没有返回直播间的信息，过一会儿再试"), "douyin live: empty body from room/web/enter"))
}

/// 用户编号 → 房间号。没在播的时候接口报参数错误，是 None
pub async fn rid_of_user(http: &reqwest::Client, sec_uid: &str) -> Result<Option<String>, Failure> {
    let host = crate::live::test_origin().unwrap_or_else(|| "https://webcast.amemv.com".into());
    let api = format!("{host}/webcast/room/reflow/info/?verifyFp=&type_id=0&live_id=1&room_id=2&sec_user_id={sec_uid}&app_id=1128");
    let v: Value = http.get(&api).timeout(TIMEOUT).send().await.map_err(net)?.json().await.map_err(net)?;
    Ok(s(&v, "/data/room/owner/web_rid").filter(|r| is_rid(r)).map(str::to_string))
}

fn s<'a>(v: &'a Value, p: &str) -> Option<&'a str> {
    v.pointer(p).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty())
}

/// 接口的回复 → 直播间
fn room_of(v: &Value, rid: &str) -> Result<Room, Failure> {
    let code = v.get("status_code").and_then(Value::as_i64).unwrap_or(-1);
    let Some(name) = s(v, "/data/user/nickname").filter(|_| code == 0) else {
        let why = s(v, "/data/prompts").unwrap_or_default();
        return Err(Failure::new(ErrorCode::Unavailable, tr!("没有找到这个抖音直播间，检查一下链接"), format!("douyin live {rid}: status_code={code} {why}")));
    };
    let mut out = Room { name: name.to_string(), avatar: s(v, "/data/user/avatar_thumb/url_list/0").map(str::to_string), live: None };
    let Some(r) = v.pointer("/data/data/0").filter(|r| r.get("status").and_then(Value::as_i64) == Some(2)) else { return Ok(out) };
    let Some(id) = s(r, "/id_str") else { return Ok(out) };
    out.live = Some(Live { id: id.to_string(), title: s(r, "/title").unwrap_or_default().to_string(), cover: s(r, "/cover/url_list/0").map(str::to_string), formats: formats(r) });
    Ok(out)
}

/// 各档清晰度 → yt-dlp 的格式表。先用 HLS：yt-dlp 会交给 ffmpeg 录，停的时候收得了尾；没有 HLS 的才用 FLV
fn formats(room: &Value) -> Vec<Value> {
    let headers = json!({"Referer": "https://live.douyin.com/"});
    // 线路给的是 http，https 一样能用
    let https = |u: &str| match u.strip_prefix("http://") {
        Some(rest) if !rest.starts_with("127.0.0.1:") => format!("https://{rest}"),
        _ => u.to_string(),
    };
    let pull = room.pointer("/stream_url/live_core_sdk_data/pull_data");
    let data = pull.and_then(|p| s(p, "/stream_data")).and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null);
    let named: Vec<&Value> = pull.and_then(|p| p.pointer("/options/qualities")).and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let mut list = vec![];
    for (key, q) in data.get("data").and_then(Value::as_object).into_iter().flatten() {
        // ao 是只有声音的一条，只有 FLV；要声音时从最好的那档里抽
        if key == "ao" {
            continue;
        }
        let Some(m) = q.get("main") else { continue };
        let (url, proto) = match (s(m, "/hls"), s(m, "/flv")) {
            (Some(u), _) => (https(u), "m3u8_native"),
            (None, Some(u)) => (https(u), "https"),
            _ => continue,
        };
        let name = named.iter().find(|n| s(n, "/sdk_key") == Some(key));
        let p = s(m, "/sdk_params").and_then(|t| serde_json::from_str::<Value>(t).ok()).unwrap_or(Value::Null);
        let size = s(&p, "/resolution").and_then(|r| r.split_once('x')).and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)));
        let codec = match s(&p, "/VCodec") {
            Some("h265" | "bytevc1") => "hevc",
            Some("h266" | "bytevc2") => "vvc",
            _ => "h264",
        };
        let mut f = json!({
            "format_id": key, "url": url, "protocol": proto, "ext": "mp4", "vcodec": codec, "acodec": "aac", "http_headers": headers,
            // 排先后用网站自己给的等级：原画和蓝光一样大时要原画
            "quality": name.and_then(|n| n.get("level")).and_then(Value::as_i64).unwrap_or(0),
            "format_note": name.and_then(|n| s(n, "/name")).unwrap_or(key),
        });
        if let Some((w, h)) = size {
            f["width"] = json!(w);
            f["height"] = json!(h);
        }
        if let Some(n) = p.get("fps").and_then(Value::as_u64).filter(|n| *n > 0) {
            f["fps"] = json!(n);
        }
        if let Some(b) = p.get("vbitrate").and_then(Value::as_f64).filter(|b| *b > 0.0) {
            f["vbr"] = json!(b / 1000.0);
        }
        list.push(f);
    }
    list.sort_by_key(|f| f["quality"].as_i64());
    list
}

/// 正在播的直播间 → yt-dlp 的信息 JSON
fn to_info(rid: &str, name: &str, l: &Live) -> Value {
    let page = room_url(rid);
    let mut v = json!({
        "_type": "video", "id": rid, "title": crate::live::name_title(name, &l.title), "webpage_url": page, "original_url": page,
        "webpage_url_domain": "douyin.com", "extractor": "douyin:live", "extractor_key": "DouyinLive", "ext": "mp4",
        "uploader": name, "channel": name, "is_live": true, "live_status": "is_live", "epoch": crate::util::now_ms() / 1000, "formats": l.formats,
    });
    if let Some(c) = &l.cover {
        v["thumbnail"] = json!(c);
    }
    if let Some(best) = l.formats.last() {
        v["width"] = best["width"].clone();
        v["height"] = best["height"].clone();
    }
    v
}

/// 读一个直播间：没在播、正在播但没说要录，都是失败（错误码 live_upcoming、live），带着已经知道的标题和封面
pub async fn probe(cx: &Cx<'_>, rid: &str) -> Result<Probed, Failure> {
    let r = room(cx.http, rid).await?;
    let fail = |code, msg: String, title: String, cover: Option<String>| {
        let mut f = Failure::new(code, msg, format!("douyin live {rid}: live_status=is_live"));
        f.site = Some(SITE.into());
        f.known = Some(Known { title: Some(title), uploader: Some(r.name.clone()), thumbnail: cover, duration: None });
        f
    };
    let Some(l) = &r.live else {
        return Err(crate::live::not_live(SITE, &r.name, r.avatar.clone(), format!("douyin live {rid}: not live")));
    };
    if !cx.req.record_live {
        return Err(fail(ErrorCode::Live, tr!("这是正在进行的直播"), crate::live::name_title(&r.name, &l.title), l.cover.clone()));
    }
    if l.formats.is_empty() {
        return Err(fail(ErrorCode::NoMedia, tr!("这场直播没有给出能录的直播流，可能要登录或者付费才能看"), crate::live::name_title(&r.name, &l.title), l.cover.clone()));
    }
    let raw = to_info(rid, &r.name, l);
    Ok(Probed::Video { info: info_from_json(&raw), raw, playlist: None, extra: vec![] })
}

/// 抖音直播间的站点模块
pub struct DouyinLive;

impl Site for DouyinLive {
    fn key(&self) -> &'static str {
        "douyin-live"
    }

    fn matches(&self, url: &str) -> bool {
        is_link(url)
    }

    fn probe<'a>(&'a self, cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
        Box::pin(async move {
            let id = match (rid(url), user_of(url)) {
                (Some(r), _) => r,
                (None, Some(u)) => match rid_of_user(cx.http, &u).await {
                    Ok(Some(r)) => r,
                    Ok(None) => return Some(Err(Failure::new(ErrorCode::LiveUpcoming, tr!("这场直播已经结束了"), "douyin live: shared room is not live"))),
                    Err(f) => return Some(Err(f)),
                },
                _ => return None,
            };
            Some(probe(cx, &id).await)
        })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn links() {
        for u in ["https://live.douyin.com/80017709309", "https://live.douyin.com/80017709309?enter_from=x", "https://www.douyin.com/root/live/80017709309", "https://www.douyin.com/follow/live/80017709309?a=1"] {
            assert_eq!(rid(u).as_deref(), Some("80017709309"), "{u}");
        }
        for u in ["https://live.douyin.com/", "https://live.douyin.com/category/4_103_1_1", "https://www.douyin.com/video/7693510493986868901", "https://live.bilibili.com/545068", "https://evil.com/live.douyin.com/80017709309"] {
            assert_eq!(rid(u), None, "{u}");
        }
        let me = "MS4wLjABAAAAcud_llwUN1kpfpzeb3Xqbq8nsRwU7lxVzg3OSv31hNMPz95UspEw1L53dX-UDrE4";
        assert_eq!(user_of(&format!("https://webcast.amemv.com/douyin/webcast/reflow/7724988909562137344?u_code=1&sec_user_id={me}&x=1")).as_deref(), Some(me));
        assert_eq!(user_of(&format!("https://www.douyin.com/user/{me}?from=x")).as_deref(), Some(me));
        assert_eq!(user_of("https://www.douyin.com/user/self"), None);
        assert_eq!(user_of("https://live.douyin.com/80017709309"), None);
    }

    /// 接口的回复，按 2026-12-30 实测的样子（去掉用不上的字段）。`base` 是直播流的地址前面那一段
    pub(crate) fn reply(session: Option<&str>, base: &str) -> Value {
        let q = |k: &str, res: &str, codec: &str, hls: bool| {
            let p = json!({"VCodec": codec, "vbitrate": 4_000_000, "resolution": res, "fps": 30}).to_string();
            json!({"main": {"hls": if hls { format!("{base}/{k}.m3u8") } else { String::new() }, "flv": format!("{base}/{k}.flv"), "sdk_params": p}})
        };
        let user = json!({"nickname": "东方甄选", "sec_uid": "MS4wLjABAAAA", "avatar_thumb": {"url_list": ["https://p11.douyinpic.com/a.jpeg"]}});
        let Some(id) = session else {
            return json!({"status_code": 0, "data": {"user": user, "data": [{"id_str": "1", "status": 4, "title": "唱歌"}]}});
        };
        let data = json!({"data": {"origin": q("origin", "1080x1920", "h264", true), "uhd": q("uhd", "1080x1920", "h264", true), "hd": q("hd", "720x1280", "h265", true), "ld": q("ld", "540x960", "h264", false), "ao": q("ao", "", "h264", false)}});
        let names = json!([{"name": "标清", "sdk_key": "ld", "level": 1}, {"name": "超清", "sdk_key": "hd", "level": 3}, {"name": "蓝光", "sdk_key": "uhd", "level": 4}, {"name": "原画", "sdk_key": "origin", "level": 5}]);
        json!({"status_code": 0, "data": {"user": user, "data": [{
            "id_str": id, "status": 2, "title": "美好生活，尽在东方甄选~", "cover": {"url_list": ["https://p11-webcast.douyinpic.com/c.png"]},
            "stream_url": {"live_core_sdk_data": {"pull_data": {"options": {"qualities": names}, "stream_data": data.to_string()}}},
        }]}})
    }

    #[test]
    fn reads_reply() {
        let off = room_of(&reply(None, ""), "1").unwrap();
        assert!(off.name == "东方甄选" && off.live.is_none());
        let on = room_of(&reply(Some("7724988909562137344"), "http://pull-hls-f26.douyinliving.com/fantasy"), "80017709309").unwrap();
        let l = on.live.unwrap();
        assert_eq!(l.id, "7724988909562137344");
        let v = to_info("80017709309", &on.name, &l);
        let f = v["formats"].as_array().unwrap();
        // 只有声音的那条不要；从差到好排；http 换成 https；没有 HLS 的用 FLV
        assert_eq!(f.iter().map(|x| x["format_id"].as_str().unwrap()).collect::<Vec<_>>(), ["ld", "hd", "uhd", "origin"]);
        assert_eq!((f[3]["url"].as_str(), f[3]["protocol"].as_str()), (Some("https://pull-hls-f26.douyinliving.com/fantasy/origin.m3u8"), Some("m3u8_native")));
        assert_eq!((f[0]["protocol"].as_str(), f[1]["vcodec"].as_str(), f[1]["width"].as_u64()), (Some("https"), Some("hevc"), Some(720)));
        assert_eq!((v["title"].as_str(), v["live_status"].as_str(), v["height"].as_u64()), (Some("东方甄选 - 美好生活，尽在东方甄选~"), Some("is_live"), Some(1920)));
        // 没有这个房间
        let f = room_of(&json!({"data": {"prompts": "该内容暂时无法无法查看"}, "status_code": 4001038}), "999999999999").unwrap_err();
        assert_eq!(f.code, ErrorCode::Unavailable);
    }
}
