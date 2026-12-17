//! 小红书的图文笔记（2026-11-30，参考 sdown）：粘笔记链接也能下原图和实况图（原来报「这是图片帖，用插件下」）。
//! 只依赖 Captae 里的小红书登录状态，桌面端、命令行、服务器都一样；没有登录状态时不读，交回 yt-dlp。
//!
//! 1. 短链（xhslink.com）先跟一次跳转。
//! 2. 带这个网站的登录状态请求笔记网页，读里面的 `window.__INITIAL_STATE__`（JSON，里面的 `undefined` 换成 null）：
//!    `note.noteDetailMap[笔记编号].note`，`type` 是 `video` 的视频笔记交回 yt-dlp（它有小红书的提取器），`normal` 是图文。
//! 3. 每张图：显示用的地址（`urlDefault`，或 `infoList` 里 `WB_DFT` 那一档）换成原图 `sns-img-qc.xhscdn.com/<fileId>`（和插件 `sites/xhs.js` 的 `original` 同一条规则）；
//!    原图可能是 HEIC，备用一个同尺寸的 JPEG（`?imageView2/2/format/jpg/q/95`）。实况图（`livePhoto`）的视频在 `stream.h264[0].masterUrl`（没有就 h265、av1）。
//! 4. 没登录时网页会跳到登录页或「当前笔记暂时无法浏览」（error_code 300031，2026-11-30 实测：不带 xsec_token 跳 404，带了跳登录页）：
//!    报「要登录」，走现有的登录（login.rs 的小红书）。读到网页但没有这条笔记：报「要验证」。

use crate::engine::gallery::{Gallery, Item};
use crate::errors::{self, ErrorCode, Failure};
use serde_json::Value;
use std::time::Duration;

/// 笔记编号：24 位十六进制
fn note_id_in(path: &str) -> Option<String> {
    path.split('/').filter(|s| s.len() == 24 && s.chars().all(|c| c.is_ascii_hexdigit())).last().map(str::to_string)
}

fn host_ok(h: &str, d: &str) -> bool {
    h == d || h.ends_with(&format!(".{d}"))
}

/// 小红书、rednote 的笔记地址（`/explore/<id>`、`/discovery/item/<id>`、`/user/profile/<uid>/<id>`）里的笔记编号
pub fn note_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    let h = u.host_str()?.to_ascii_lowercase();
    if !(host_ok(&h, "xiaohongshu.com") || host_ok(&h, "rednote.com")) {
        return None;
    }
    let p = u.path();
    // 个人主页 /user/profile/<用户编号> 也是 24 位，后面再跟一段才是笔记
    let in_profile = p.starts_with("/user/profile/") && p.split('/').filter(|x| !x.is_empty()).count() >= 4;
    if !(p.starts_with("/explore/") || p.starts_with("/discovery/item/") || in_profile) {
        return None;
    }
    note_id_in(p)
}

pub fn is_short(url: &str) -> bool {
    url::Url::parse(url.trim()).ok().and_then(|u| u.host_str().map(|h| host_ok(&h.to_ascii_lowercase(), "xhslink.com"))).unwrap_or(false)
}

/// 网页里的 `window.__INITIAL_STATE__=…</script>`。是 JS 字面量，里面会有 `undefined`：只换不在字符串里的
pub fn initial_state(html: &str) -> Option<Value> {
    // 找「window.__INITIAL_STATE__」后面（隔着空白）紧跟一个 = 的那一处，不是 == / ===（网页别处可能写 if (window.__INITIAL_STATE__ …)）
    let key = "window.__INITIAL_STATE__";
    let mut from = 0;
    let body = loop {
        let at = from + html[from..].find(key)? + key.len();
        let rest = html[at..].trim_start();
        if rest.starts_with('=') && !rest.starts_with("==") {
            break &rest[1..];
        }
        from = at;
    };
    let end = body.find("</script>")?;
    let js = body[..end].trim().trim_end_matches(';');
    let mut out = String::with_capacity(js.len());
    let (mut in_str, mut esc) = (false, false);
    let b = js.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
        } else if c == '"' {
            in_str = true;
        } else if js[i..].starts_with("undefined") && !js[..i].ends_with(|x: char| x.is_ascii_alphanumeric() || x == '_') {
            out.push_str("null");
            i += "undefined".len();
            continue;
        }
        // 按字符拷（中文是多字节）
        let ch = js[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    serde_json::from_str(&out).ok()
}

/// 显示用的地址（sns-webpic-qc.xhscdn.com/<日期>/<签名>/<fileId>!nd_dft_…，或 rednotecdn.com）→ 原图地址；认不出的原样返回
pub fn original(u: &str) -> String {
    let Ok(x) = url::Url::parse(u) else { return u.to_string() };
    let h = x.host_str().unwrap_or("").to_ascii_lowercase();
    let p: Vec<&str> = x.path().split('/').filter(|s| !s.is_empty()).collect();
    if !(host_ok(&h, "xhscdn.com") || host_ok(&h, "rednotecdn.com")) || p.len() < 3 || !(8..=14).contains(&p[0].len()) || !p[0].chars().all(|c| c.is_ascii_digit()) {
        return u.to_string();
    }
    let id = p[2..].join("/");
    let id = id.split('!').next().unwrap_or("");
    if id.is_empty() {
        u.to_string()
    } else {
        format!("https://sns-img-qc.xhscdn.com/{id}")
    }
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str).filter(|x| !x.is_empty())
}

/// 实况图的视频：stream 里 h264 优先（「照片」和各家播放器都认），没有再 h265、av1
fn live_url(img: &Value) -> Option<String> {
    let st = img.get("stream")?;
    ["h264", "h265", "av1"]
        .iter()
        .find_map(|k| st.get(*k).and_then(Value::as_array).and_then(|l| l.iter().find_map(|x| s(x, "masterUrl").or_else(|| x.get("backupUrls")?.get(0)?.as_str()))).map(str::to_string))
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
}

/// 笔记 JSON → 图集。视频笔记是 None（交回 yt-dlp）
pub fn to_gallery(note: &Value, page: &str) -> Option<Gallery> {
    if s(note, "type") == Some("video") {
        return None;
    }
    let imgs = note.get("imageList").and_then(Value::as_array)?;
    let items: Vec<Item> = imgs
        .iter()
        .filter_map(|img| {
            let shown = s(img, "urlDefault")
                .or_else(|| img.get("infoList").and_then(Value::as_array).and_then(|l| l.iter().find(|x| s(x, "imageScene") == Some("WB_DFT")).and_then(|x| s(x, "url"))))
                .or_else(|| s(img, "url"))?;
            if !shown.starts_with("http://") && !shown.starts_with("https://") {
                return None;
            }
            let url = original(shown);
            let jpg = (url != shown).then(|| format!("{url}?imageView2/2/format/jpg/q/95"));
            let live = img.get("livePhoto").and_then(Value::as_bool).unwrap_or(false).then(|| live_url(img)).flatten();
            Some(Item { url, alt: jpg, live })
        })
        .collect();
    if items.is_empty() {
        return None;
    }
    let title = s(note, "title").map(str::to_string).or_else(|| s(note, "desc").map(|d| d.lines().next().unwrap_or("").chars().take(60).collect())).unwrap_or_default();
    let author = note.get("user").and_then(|u| s(u, "nickname").or_else(|| s(u, "nickName"))).map(str::to_string);
    Some(Gallery { title, author, page: page.to_string(), site: "小红书".into(), referer: "https://www.xiaohongshu.com/".into(), items })
}

/// 网页的 __INITIAL_STATE__ 里这条笔记的 JSON
pub fn note_in_state(state: &Value, id: &str) -> Option<Value> {
    let map = state.get("note")?.get("noteDetailMap")?;
    // 键不是这个编号时，只认 noteId 对得上的那条（不拿第一条凑数，免得下成别的笔记）
    let entry = map.get(id).or_else(|| map.as_object()?.values().find(|v| v.get("note").and_then(|n| s(n, "noteId")) == Some(id)))?;
    entry.get("note").filter(|n| n.is_object() && n.get("imageList").is_some()).cloned()
}

/// 有没有小红书（或 rednote）的登录状态
fn signed_in(jar: &crate::login::Jar) -> bool {
    ["https://www.xiaohongshu.com/", "https://www.rednote.com/"].iter().any(|u| jar.header_for(u).is_some_and(|c| !c.is_empty()))
}

/// 调试版的测试开关：CAPTAE_TEST_XHS_ORIGIN=http://127.0.0.1:端口 时笔记网页改到本机的测试服务上读（只认本机）。
/// 正式版编译不进去，永远是 None（打包检查会查程序里有没有 CAPTAE_TEST_ 这类字样）
#[cfg(debug_assertions)]
fn test_origin() -> Option<String> {
    std::env::var("CAPTAE_TEST_XHS_ORIGIN").ok().filter(|o| o.starts_with("http://127.0.0.1:"))
}
#[cfg(not(debug_assertions))]
fn test_origin() -> Option<String> {
    None
}

fn host_of(u: &str) -> String {
    url::Url::parse(u).ok().and_then(|x| x.host_str().map(str::to_ascii_lowercase)).unwrap_or_default()
}

/// 请求一次笔记网页（带这个地址该带的登录状态），返回落到的地址和网页
async fn fetch_page(http: &reqwest::Client, u: &str, test: Option<&str>, jar: Option<&crate::login::Jar>) -> Result<(String, String), Failure> {
    // 实测用：CAPTAE_TEST_XHS_ORIGIN 时改到本机的测试服务上读，不带真的登录状态
    let fetch_url = match test {
        Some(o) => url::Url::parse(u).map(|x| format!("{o}{}?{}", x.path(), x.query().unwrap_or(""))).unwrap_or(u.to_string()),
        None => u.to_string(),
    };
    let mut req = http.get(&fetch_url).header("Referer", "https://www.xiaohongshu.com/").header("Accept-Language", "zh-CN,zh;q=0.9");
    // 登录状态连同登录 / 验证窗口的 User-Agent 一起带（issue #11：原来只带 cookie、User-Agent 是 Captae 默认的 Chrome，
    // 和做验证的那个窗口对不上，验证过的结果用不上，又报「要验证」）
    if let (None, Some(j)) = (test, jar) {
        req = j.apply(req, u, &Default::default());
    }
    let net = |e: String| errors::by_code(ErrorCode::Network, u, format!("xiaohongshu page: {e}"));
    let resp = match tokio::time::timeout(Duration::from_secs(20), req.send()).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(net(e.to_string())),
        Err(_) => return Err(net("timeout".into())),
    };
    let landed = resp.url().to_string();
    let html = match tokio::time::timeout(Duration::from_secs(20), resp.text()).await {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => return Err(net(e.to_string())),
        Err(_) => return Err(net("timeout reading body".into())),
    };
    Ok((landed, html))
}

/// 小红书的图文笔记：读成图集。不是小红书的笔记、是视频笔记、没有小红书的登录状态（没登录，或者设置成从浏览器读）时返回 None，
/// 照旧交给 yt-dlp：视频笔记它不登录也能下；图文它报「图片帖」，`ytdlp::probe_url` 再翻成「要登录」。
/// 只靠登录状态和普通的请求，不用网页环境：桌面端、命令行、服务器都能读（1.0 起；原来只在桌面端读）。
/// 手机端不读，见 [`Xiaohongshu`] 的 `ready`
pub async fn probe(http: &reqwest::Client, url: &str, jar: Option<&crate::login::Jar>) -> Option<Result<Gallery, Failure>> {
    let start = if is_short(url) {
        let r = tokio::time::timeout(Duration::from_secs(15), http.get(url).send()).await.ok()?.ok()?;
        r.url().to_string()
    } else {
        url.to_string()
    };
    let id = note_id(&start)?;
    let test = test_origin();
    if test.is_none() && !jar.is_some_and(signed_in) {
        return None;
    }
    let (mut landed, mut html) = match fetch_page(http, &start, test.as_deref(), jar).await {
        Ok(x) => x,
        Err(f) => return Some(Err(f)),
    };
    // 大陆以外会从 xiaohongshu.com 跳到 rednote.com：reqwest 换域名跳转时把 Cookie 去掉了，用那边的登录状态再请求一次落到的地址
    // （落到登录页时，要去的地址在 redirectPath 里）
    if test.is_none() && host_of(&landed) != host_of(&start) {
        let target = url::Url::parse(&landed)
            .ok()
            .and_then(|u| u.query_pairs().find(|(k, _)| k == "redirectPath").map(|(_, v)| v.to_string()))
            .filter(|t| note_id(t).is_some())
            .unwrap_or_else(|| landed.clone());
        if note_id(&target).is_some() {
            match fetch_page(http, &target, None, jar).await {
                Ok(x) => (landed, html) = x,
                Err(f) => return Some(Err(f)),
            }
        }
    }
    if landed.contains("/login") {
        return Some(Err(errors::by_code(ErrorCode::NeedLogin, &start, format!("xiaohongshu page: redirected to {landed}"))));
    }
    // 「当前笔记暂时无法浏览」（error_code 300031）：笔记删了、设成仅自己可见，或者链接不完整（少了 App 分享时带的 xsec_token）
    if landed.contains("/404") || landed.contains("error_code=300031") {
        return Some(Err(Failure::new(ErrorCode::Unavailable, crate::tr!("小红书说这条笔记暂时看不了：可能已经删了，或者链接不完整，用 App 里「分享」复制的完整链接试试"), format!("xiaohongshu page: {landed}"))));
    }
    let Some(state) = initial_state(&html) else {
        return Some(Err(errors::by_code(ErrorCode::NeedVerify, &start, format!("xiaohongshu page: no __INITIAL_STATE__ ({} bytes) at {landed}", html.len()))));
    };
    let Some(note) = note_in_state(&state, &id) else {
        return Some(Err(missing_note(&start, &landed, &id)));
    };
    to_gallery(&note, &start).map(Ok)
}

/// 网页正常打开、里面却没有这条笔记时怎么报（issue #11）：落到验证页的才是「要验证」；
/// 链接里没有 `xsec_token`（不是从 App、网页「分享」复制的）多半是链接不完整，验证多少次都没用，照「暂时看不了」那样说清楚
fn missing_note(start: &str, landed: &str, id: &str) -> Failure {
    let raw = format!("xiaohongshu page: note {id} not in state at {landed}");
    let low = landed.to_ascii_lowercase();
    if low.contains("captcha") || low.contains("/website-login/verify") || low.contains("verifytype") {
        return errors::by_code(ErrorCode::NeedVerify, start, raw);
    }
    let has_token = url::Url::parse(start).is_ok_and(|u| u.query_pairs().any(|(k, v)| k == "xsec_token" && !v.is_empty()));
    if !has_token {
        return Failure::new(ErrorCode::Unavailable, crate::tr!("小红书说这条笔记暂时看不了：可能已经删了，或者链接不完整，用 App 里「分享」复制的完整链接试试"), raw);
    }
    errors::by_code(ErrorCode::NeedVerify, start, raw)
}

/// 小红书的站点模块：图文笔记读成图集；视频笔记、没有登录状态时不归它读，交回 yt-dlp
pub struct Xiaohongshu;

impl crate::sites::Site for Xiaohongshu {
    fn key(&self) -> &'static str {
        "xiaohongshu"
    }

    fn matches(&self, url: &str) -> bool {
        note_id(url).is_some() || is_short(url)
    }

    fn login(&self) -> crate::sites::Login {
        crate::sites::Login::Required("小红书")
    }

    /// 手机端不读：手机上下好的图集现在只会把第一张存进相册，先不做（原来靠「只有桌面端有隐藏网页」挡着）
    fn ready(&self, tools: &crate::tools::Toolbox) -> bool {
        tools.runner.kind() == "desktop"
    }

    fn probe<'a>(&'a self, cx: &'a crate::sites::Cx<'a>, url: &'a str) -> futures_util::future::BoxFuture<'a, Option<Result<crate::engine::ytdlp::Probed, Failure>>> {
        Box::pin(async move {
            let jar = cx.req.auth.map(|a| a.jar());
            probe(cx.http, url, jar.as_ref()).await.map(|r| r.map(crate::engine::ytdlp::Probed::Gallery))
        })
    }

    /// 没有 Captae 里的小红书登录状态时交给了 yt-dlp，它只会说是图片帖；登录了 Captae 就能下
    fn retell(&self, url: &str, f: Failure) -> Failure {
        if f.reason.as_deref() == Some("image_post") {
            return errors::by_code(ErrorCode::NeedLogin, url, format!("xiaohongshu image note needs sign-in in Captae: {}", f.raw));
        }
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// issue #11：网页里没有这条笔记时，落到验证页才算「要验证」；链接没带 xsec_token 的说链接不完整（验证多少次都没用）
    #[test]
    fn missing_note_is_not_always_verify() {
        let id = "6affb764000000002b01e2ae";
        let bare = format!("https://www.xiaohongshu.com/discovery/item/{id}");
        let full = format!("https://www.xiaohongshu.com/explore/{id}?xsec_token=ABC&xsec_source=pc_share");
        assert_eq!(missing_note(&bare, &bare, id).code, ErrorCode::Unavailable);
        assert_eq!(missing_note(&full, &full, id).code, ErrorCode::NeedVerify, "带着 token 还没有：照旧当成要验证");
        let captcha = "https://www.xiaohongshu.com/website-login/captcha?redirectPath=x&verifyType=102";
        assert_eq!(missing_note(&bare, captcha, id).code, ErrorCode::NeedVerify);
        assert!(missing_note(&bare, &bare, id).raw.contains(&bare), "原文里记下落到的地址");
    }

    /// 没有小红书的登录状态：不读、不联网，交回 yt-dlp（没有桌面端的隐藏网页也一样，命令行和服务器就是这种情况）；
    /// yt-dlp 说「图片帖」时翻成「要登录」；手机端不归这个模块读
    #[tokio::test]
    async fn without_sign_in_goes_back_to_ytdlp() {
        use crate::sites::Site;
        if std::env::var_os("CAPTAE_TEST_XHS_ORIGIN").is_some() {
            return;
        }
        let http = reqwest::Client::new();
        let url = "https://www.xiaohongshu.com/explore/6b07ec1b000000002303f531?xsec_token=AB";
        assert!(probe(&http, url, None).await.is_none());
        let empty = crate::login::Auth::default().jar();
        assert!(probe(&http, url, Some(&empty)).await.is_none());
        let f = Xiaohongshu.retell(url, errors::image_post("ERROR: [XiaoHongShu] No video formats found!"));
        assert_eq!(f.code, ErrorCode::NeedLogin);
        let other = errors::by_code(ErrorCode::Network, url, "timeout");
        assert_eq!(Xiaohongshu.retell(url, other.clone()), other);
        assert!(Xiaohongshu.ready(&crate::tools::Toolbox::default()));
        assert!(!Xiaohongshu.ready(&crate::tools::Toolbox::default().with_runner(std::sync::Arc::new(crate::tools::InProcessRunner))));
    }

    #[test]
    fn ids_and_links() {
        assert_eq!(note_id("https://www.xiaohongshu.com/explore/6b07ec1b000000002303f531?xsec_token=AB"), Some("6b07ec1b000000002303f531".into()));
        assert_eq!(note_id("https://www.xiaohongshu.com/discovery/item/6b07ec1b000000002303f531"), Some("6b07ec1b000000002303f531".into()));
        assert_eq!(note_id("https://www.rednote.com/user/profile/5a0000000000000000000001/6b07ec1b000000002303f531"), Some("6b07ec1b000000002303f531".into()));
        assert_eq!(note_id("https://www.xiaohongshu.com/user/profile/5a0000000000000000000001"), None);
        assert_eq!(note_id("https://www.example.com/explore/6b07ec1b000000002303f531"), None);
        assert!(is_short("http://xhslink.com/a/AbCd"));
        assert!(!is_short("https://www.xiaohongshu.com/explore/x"));
    }

    #[test]
    fn original_image_rule() {
        assert_eq!(original("http://sns-webpic-qc.xhscdn.com/202611281200/0123abcd/1040g2sg31abc!nd_dft_wlteh_webp_3"), "https://sns-img-qc.xhscdn.com/1040g2sg31abc");
        assert_eq!(original("https://sns-webpic.rednotecdn.com/20261128/sig/spectrum/1040g0k0abc!nd_dft_wgth_webp_3"), "https://sns-img-qc.xhscdn.com/spectrum/1040g0k0abc");
        assert_eq!(original("https://example.com/a.jpg"), "https://example.com/a.jpg");
    }

    /// 网页里的 JS：undefined 换成 null，字符串里的 undefined、中文原样
    #[test]
    fn state_from_html() {
        let html = r#"<script>window.__INITIAL_STATE__={"a":undefined,"b":"undefined 不变","c":[1,undefined],"undefinedKey":2}</script><script>x()</script>"#;
        let v = initial_state(html).unwrap();
        assert_eq!(v["a"], Value::Null);
        assert_eq!(v["b"], "undefined 不变");
        assert_eq!(v["c"][1], Value::Null);
        assert_eq!(v["undefinedKey"], 2);
        assert!(initial_state("<html>没有</html>").is_none());
        // 前面有别的写法（判断有没有）时，找真正赋值的那一处
        let html2 = r#"<script>if (window.__INITIAL_STATE__ === undefined) {}</script><script>window.__INITIAL_STATE__ = {"a":1}</script>"#;
        assert_eq!(initial_state(html2).unwrap()["a"], 1);
    }

    fn note() -> Value {
        json!({
            "noteId": "6b07ec1b000000002303f531", "type": "normal", "title": "", "desc": "秋天的公园\n第二行",
            "user": {"nickname": "小明"},
            "imageList": [
                {"urlDefault": "http://sns-webpic-qc.xhscdn.com/202611281200/sig/1040g2a!nd_dft_wlteh_webp_3", "livePhoto": false},
                {"infoList": [{"imageScene": "WB_PRV", "url": "http://x/prv"}, {"imageScene": "WB_DFT", "url": "http://sns-webpic-qc.xhscdn.com/202611281200/sig/1040g2b!nd_dft"}],
                 "livePhoto": true, "stream": {"h264": [{"masterUrl": "http://sns-video-bd.xhscdn.com/stream/live.mp4"}], "h265": []}},
                {"urlDefault": "", "livePhoto": false}
            ]
        })
    }

    #[test]
    fn note_to_gallery() {
        let g = to_gallery(&note(), "https://www.xiaohongshu.com/explore/6b07ec1b000000002303f531").unwrap();
        assert_eq!(g.title, "秋天的公园");
        assert_eq!(g.author.as_deref(), Some("小明"));
        assert_eq!(g.items.len(), 2);
        assert_eq!(g.items[0].url, "https://sns-img-qc.xhscdn.com/1040g2a");
        assert_eq!(g.items[0].alt.as_deref(), Some("https://sns-img-qc.xhscdn.com/1040g2a?imageView2/2/format/jpg/q/95"));
        assert_eq!(g.items[0].live, None);
        assert_eq!(g.items[1].live.as_deref(), Some("http://sns-video-bd.xhscdn.com/stream/live.mp4"));
        // 视频笔记交回 yt-dlp
        let mut v = note();
        v["type"] = json!("video");
        assert!(to_gallery(&v, "p").is_none());
        // 从网页的整份 state 里取
        let state = json!({"note": {"noteDetailMap": {"6b07ec1b000000002303f531": {"note": note()}}}});
        assert!(note_in_state(&state, "6b07ec1b000000002303f531").is_some());
        assert!(note_in_state(&json!({"note": {"noteDetailMap": {"x": {"note": {}}}}}), "x").is_none());
        assert!(note_in_state(&json!({"note": {"noteDetailMap": {"other": {"note": note()}}}}), "6b07ec1b000000002303f531").is_some());
        assert!(note_in_state(&json!({"note": {"noteDetailMap": {"other": {"note": {"noteId": "x", "imageList": []}}}}}), "6b07ec1b000000002303f531").is_none());
    }
}
