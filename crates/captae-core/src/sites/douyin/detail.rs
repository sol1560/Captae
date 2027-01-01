//! 抖音：取详情（「取详情」这一层；取到以后怎么换算见 `convert.rs`）。
//!
//! 要的是详情接口 `/aweme/v1/web/aweme/detail/?aweme_id=<编号>` 的回复原文。按这台机器上有什么依次试（[`ways`]）：
//!
//! 1. [`Via::Page`]：桌面端的隐藏网页（`webpage::reader()`）。打开视频页，接住网页自己请求到的详情。有它就先用它；
//!    开了 [`ATTEMPTS`] 次都没拿到（被拦的那段时间）而这台机器有 deno 时，退到下面第 2 种再试一次（`or_signed`）
//! 2. [`Via::Signed`]：没有桌面端时，用附带的 deno 执行抖音网页自己的签名脚本，再直接请求详情接口（`sign.rs`）。读一次 1 秒多，不用浏览器
//! 3. [`Via::Browser`]：上一种连着失败、而这台机器配了无界面浏览器（环境变量 `CAPTAE_BROWSER`）时，在浏览器里打开视频页读（`webpage/cdp.rs`），
//!    不让网页加载 `*bdms*`
//!
//! 后两种都不行：报「这台机器上读抖音要桌面端或带浏览器的镜像」，并从给搜索引擎看的网页里补上标题、作者、封面（`crawler.rs`）。
//!
//! 在网页里读（1、3）时，网页自己的详情请求有时会被抖音拦下（回 `Blocked by ArgusSecurityPlugin Sign Invalid`，网页改播推荐流里别的视频）：
//! 2026-11-28 桌面端离屏连开 8 次被拦 3 次。被拦就重新打开，最多 [`ATTEMPTS`] 次；桌面端都不行按「要验证」报
//! （在登录窗口里打开一次抖音网页，那份存储里的状态会好一些，读取用的是同一份）。
//! 安卓的网页能挡住单个请求，第 1、3 次和无界面浏览器一样不加载 `bdms`（[`PAGE_BLOCK`]）。

use super::convert::usable;
use super::{crawler, sign};
use crate::errors::{self, ErrorCode, Failure};
use crate::sites::Cx;
use crate::tools::Toolbox;
use crate::tr;
use crate::webpage::{self, cdp, Capture, Reader, Verdict};
use futures_util::future::BoxFuture;
use std::sync::Arc;
use std::time::Duration;

/// 最多打开几次网页
pub const ATTEMPTS: usize = 3;
/// 每次最多等多久（网页 850 KB，详情一般几秒内就请求到了）
// 安卓上等久一点：慢的手机（2027-01-01 在 GitHub 没有显卡的模拟器上）20 秒里网页还没跑到发请求那一步，收掉重开又要从头来
const PAGE_TIMEOUT: Duration = Duration::from_secs(if cfg!(target_os = "android") { 45 } else { 20 });
/// 同一个网页里被拦几次就不等了（网页自己会再请求四五次，然后改播推荐流）
const BLOCKED_ENOUGH: usize = 3;
/// 无界面浏览器里不让网页加载的地址：算 a_bogus 的脚本。不加载它，网页的详情请求就不带 a_bogus，反而不被拦（S5）
const BROWSER_BLOCK: &[&str] = &["*bdms*"];
/// 同一个脚本，App 里看不见的网页不加载它（只有安卓做得到，见 [`Capture::block`]）
const PAGE_BLOCK: &[&str] = &["bdms"];

/// 取详情的一种办法
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// 桌面端的隐藏网页
    Page,
    /// deno 执行抖音的签名脚本，再直接请求
    Signed,
    /// 无界面浏览器
    Browser,
}

/// 没取到
#[derive(Debug)]
pub enum Miss {
    /// 隐藏网页打不开：不归这里读，照旧交给 yt-dlp
    NoReader,
    /// 试过了，没给出详情
    Failed(Failure),
}

/// 这台机器上现在能用的取法，按先后。空的表示读不了抖音（手机端；没有 deno 也没配浏览器的命令行）
pub fn ways(tools: &Toolbox) -> Vec<Via> {
    // 桌面端：照旧只用隐藏网页
    if webpage::reader().is_some() {
        return vec![Via::Page];
    }
    let mut v = vec![];
    if sign::deno_of(tools).is_some() {
        v.push(Via::Signed);
    }
    if tools.runner.kind() == "desktop" && cdp::browser_path().is_some() {
        v.push(Via::Browser);
    }
    v
}

/// 取一条视频或图集的详情，返回接口的回复原文（已经用 [`usable`] 看过）
pub async fn fetch(cx: &Cx<'_>, ways: &[Via], id: &str, note: bool) -> Result<String, Miss> {
    if ways.contains(&Via::Page) {
        let first = match webpage::reader() {
            Some(r) => from_page(r, cx.req.note, id, &page_url(id), ErrorCode::NeedVerify).await,
            None => Err(Miss::NoReader),
        };
        // 隐藏网页里的详情请求被抖音拦下的那段时间（开 ATTEMPTS 次都没拿到），直接请求那一路常常照样能读（2026-12-03 实测：
        // 同一时刻桌面端 2 条都报「要验证」，命令行 4 秒读到）。所以桌面端也退一步试它；它也不行，照旧报网页那一路的「要验证」
        let signed: Option<BoxFuture<'_, Result<String, String>>> = sign::Signer::new(cx.tools, cx.http).map(|s| Box::pin(async move { s.fetch(id).await }) as BoxFuture<'_, _>);
        return or_signed(first, signed, cx.req.note).await;
    }
    let mut tries: Vec<(Via, BoxFuture<'_, Result<String, String>>)> = vec![];
    for via in ways {
        match via {
            Via::Signed => tries.push((
                *via,
                Box::pin(async move {
                    match sign::Signer::new(cx.tools, cx.http) {
                        Some(s) => s.fetch(id).await,
                        None => Err("no deno".to_string()),
                    }
                }),
            )),
            Via::Browser => tries.push((
                *via,
                Box::pin(async move {
                    let bin = cdp::browser_path().ok_or("no browser")?;
                    let reader = Arc::new(cdp::CdpReader::new(bin, cx.tools.data_dir.as_deref()).block(BROWSER_BLOCK));
                    match from_page(reader, cx.req.note, id, &page_url(id), ErrorCode::Blocked).await {
                        Ok(b) => Ok(b),
                        Err(Miss::NoReader) => Err("headless browser won't open".to_string()),
                        Err(Miss::Failed(f)) => Err(f.raw),
                    }
                }),
            )),
            Via::Page => {}
        }
    }
    match in_order(tries, cx.req.note).await {
        Ok(body) => Ok(body),
        Err(why) => {
            let origin = sign::test_origin().unwrap_or_else(|| sign::ORIGIN.to_string());
            Err(Miss::Failed(gave_up(cx.http, &origin, id, note, ways.contains(&Via::Browser), &why).await))
        }
    }
}

/// 隐藏网页没给出详情（不是「打不开」）时退到直接请求；直接请求也不行，返回网页那一路的失败（「要验证」，用户还能去网页里打开一次）
async fn or_signed(first: Result<String, Miss>, signed: Option<BoxFuture<'_, Result<String, String>>>, note: &(dyn Fn(String) + Send + Sync)) -> Result<String, Miss> {
    let (Err(Miss::Failed(f)), Some(signed)) = (&first, signed) else {
        return first;
    };
    note(tr!("网页里没读到视频信息，换直接请求再试一次"));
    match signed.await {
        Ok(body) => Ok(body),
        Err(e) => {
            tracing::warn!("抖音：隐藏网页没取到详情（{}），直接请求也没取到：{e}", f.raw);
            first
        }
    }
}

/// 依次试，谁先取到算谁的（后面的不再试）；都没取到，返回每一种的原因
async fn in_order(tries: Vec<(Via, BoxFuture<'_, Result<String, String>>)>, note: &(dyn Fn(String) + Send + Sync)) -> Result<String, Vec<String>> {
    let mut why = vec![];
    let n = tries.len();
    for (i, (via, fut)) in tries.into_iter().enumerate() {
        match fut.await {
            Ok(body) => return Ok(body),
            Err(e) => {
                tracing::warn!("抖音：{via:?} 这一路没取到详情：{e}");
                why.push(format!("{via:?}: {e}"));
                if i + 1 < n {
                    note(tr!("直接请求没读到视频信息，换无界面浏览器再试一次"));
                }
            }
        }
    }
    Err(why)
}

/// 没有桌面端、几种取法都不行：说清楚，并补上从爬虫页知道的标题、作者、封面
async fn gave_up(http: &reqwest::Client, origin: &str, id: &str, note: bool, had_browser: bool, why: &[String]) -> Failure {
    let page = format!("https://www.douyin.com/{}/{id}", if note { "note" } else { "video" });
    let message = if had_browser {
        tr!("抖音这次没给出视频信息，过一会儿再试；一直不行的话用 Captae 桌面端下")
    } else {
        tr!("抖音没给出视频信息。这台机器上读抖音要 Captae 桌面端，或者带浏览器的服务器镜像")
    };
    let mut f = Failure::new(ErrorCode::Blocked, message, format!("douyin: no aweme detail without the desktop app ({}): {page}", why.join("; ")));
    f.site = errors::site_name(&page).map(str::to_string);
    f.known = crawler::known(http, origin, id, note).await;
    f
}

/// 在网页里打开哪个地址。图集也打开 `/video/<编号>`：`/note/<编号>` 的数据是服务器直接写在网页里的，网页根本不请求详情接口；
/// 用视频页的地址打开时网页先请求详情（回复里带 images），然后自己跳去 `/note/`。
/// 2026-12-03 两边都实测过：S5 在 Chromium 里，1.0 第 1 阶段在桌面端的隐藏网页（WKWebView）里，
/// 两条公开图集用 `/note/` 各开 3 次、等满 20 秒，一次详情请求都没有（0.5.0 的抖音图集在桌面端其实读不到）
fn page_url(id: &str) -> String {
    format!("https://www.douyin.com/video/{id}")
}

/// 在网页里读：打开 `page`，接住网页自己请求到的这个编号的详情。被拦就重新打开，最多 [`ATTEMPTS`] 次。
/// `code`：都不行时报什么（桌面端是「要验证」，能在登录窗口里过；无界面浏览器没处验证，报「被拦」）
async fn from_page(reader: Arc<dyn Reader>, note: &(dyn Fn(String) + Send + Sync), id: &str, page: &str, code: ErrorCode) -> Result<String, Miss> {
    tracing::info!("抖音 {id}：yt-dlp 读不了，从看不见的网页里读（{page}）");
    let mut last: Option<String> = None;
    for n in 1..=ATTEMPTS {
        let want = format!("aweme_id={id}");
        let mut blocked = 0usize;
        let judge = Box::new(move |api: &str, body: &str| {
            // 网页还会请求推荐视频的详情：只要这个视频的
            if !api.contains(&want) {
                return Verdict::Wait;
            }
            if usable(body) {
                return Verdict::Take;
            }
            blocked += 1;
            if blocked >= BLOCKED_ENOUGH {
                Verdict::Stop
            } else {
                Verdict::Wait
            }
        });
        // 第 2 次照常加载：哪天抖音非要那个签名了，还有一次能读到
        let block = if n == 2 { &[] } else { PAGE_BLOCK };
        let seen = match reader.capture(Capture { url: page.to_string(), timeout: PAGE_TIMEOUT, judge, block }).await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("抖音 {id}：看不见的网页打不开：{e:#}");
                return Err(Miss::NoReader);
            }
        };
        tracing::info!("抖音 {id}：第 {n} 次，接住 {} 份详情，{}", seen.count, if seen.taken.is_some() { "拿到了" } else { "没拿到" });
        if let Some(body) = seen.taken {
            return Ok(body);
        }
        last = seen.last.or(last);
        if n < ATTEMPTS {
            note(tr!("抖音网页这次没给出视频信息，重新打开再试一次"));
        }
    }
    let raw = format!("douyin page: no aweme detail after {ATTEMPTS} tries (last: {}): {page}", last.as_deref().map(|s| s.chars().take(120).collect::<String>()).unwrap_or_else(|| "no response".into()));
    Err(Miss::Failed(errors::by_code(code, page, raw)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webpage::Seen;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    fn quiet() -> impl Fn(String) + Send + Sync {
        |_| {}
    }

    /// 依次试：前一种取到了，后一种碰都不碰；前一种不行才轮到后一种，并告诉用户换了办法
    #[tokio::test]
    async fn tries_in_order() {
        let touched = AtomicUsize::new(0);
        let second = || -> BoxFuture<'_, Result<String, String>> {
            Box::pin(async {
                touched.fetch_add(1, Ordering::SeqCst);
                Ok("from browser".to_string())
            })
        };
        let notes = Mutex::new(Vec::<String>::new());
        let note = |s: String| notes.lock().unwrap().push(s);
        let got = in_order(vec![(Via::Signed, Box::pin(async { Ok("from deno".to_string()) })), (Via::Browser, second())], &note).await;
        assert_eq!((got, touched.load(Ordering::SeqCst), notes.lock().unwrap().len()), (Ok("from deno".to_string()), 0, 0));
        let got = in_order(vec![(Via::Signed, Box::pin(async { Err("HTTP 403".to_string()) })), (Via::Browser, second())], &note).await;
        assert_eq!((got, touched.load(Ordering::SeqCst)), (Ok("from browser".to_string()), 1));
        assert_eq!(notes.lock().unwrap().as_slice(), ["直接请求没读到视频信息，换无界面浏览器再试一次"]);
        // 都不行：每一种的原因都留着；只有一种时不说「换一种」
        notes.lock().unwrap().clear();
        let got = in_order(vec![(Via::Signed, Box::pin(async { Err("HTTP 403".to_string()) }))], &note).await;
        assert_eq!(got, Err(vec!["Signed: HTTP 403".to_string()]));
        assert!(notes.lock().unwrap().is_empty());
    }

    /// 桌面端：隐藏网页没给出详情时退到直接请求；打不开网页、已经取到的不退；直接请求也不行，报的还是网页那一路的「要验证」
    #[tokio::test]
    async fn desktop_falls_back_to_signed() {
        let notes = Mutex::new(Vec::<String>::new());
        let note = |s: String| notes.lock().unwrap().push(s);
        let blocked = || Err(Miss::Failed(Failure::new(ErrorCode::NeedVerify, "抖音要先在网页里打开一次", "blocked 3 times")));
        let ok = || -> Option<BoxFuture<'static, Result<String, String>>> { Some(Box::pin(async { Ok("from deno".to_string()) })) };
        let bad = || -> Option<BoxFuture<'static, Result<String, String>>> { Some(Box::pin(async { Err("HTTP 403".to_string()) })) };
        // 网页被拦、直接请求读到
        assert!(matches!(or_signed(blocked(), ok(), &note).await, Ok(b) if b == "from deno"));
        assert_eq!(notes.lock().unwrap().as_slice(), ["网页里没读到视频信息，换直接请求再试一次"]);
        // 两边都不行：还是「要验证」
        assert!(matches!(or_signed(blocked(), bad(), &note).await, Err(Miss::Failed(f)) if f.code == ErrorCode::NeedVerify));
        // 没有 deno：原样
        assert!(matches!(or_signed(blocked(), None, &note).await, Err(Miss::Failed(f)) if f.code == ErrorCode::NeedVerify));
        // 网页取到了、网页打不开：都不碰直接请求
        notes.lock().unwrap().clear();
        assert!(matches!(or_signed(Ok("from page".to_string()), bad(), &note).await, Ok(b) if b == "from page"));
        assert!(matches!(or_signed(Err(Miss::NoReader), ok(), &note).await, Err(Miss::NoReader)));
        assert!(notes.lock().unwrap().is_empty());
    }

    /// 假的看不见的网页：每次打开照剧本交出几份回复
    struct Scripted {
        /// 每次打开交出的（接口地址，回复）
        pages: Mutex<Vec<Vec<(String, String)>>>,
        opened: Mutex<Vec<String>>,
        /// 每次打开有没有挡住签名脚本
        blocked: Mutex<Vec<bool>>,
    }

    impl Reader for Scripted {
        fn capture(&self, mut c: Capture) -> BoxFuture<'static, anyhow::Result<Seen>> {
            self.opened.lock().unwrap().push(c.url.clone());
            self.blocked.lock().unwrap().push(c.block == PAGE_BLOCK);
            let mut pages = self.pages.lock().unwrap();
            let replies = if pages.is_empty() { vec![] } else { pages.remove(0) };
            let mut seen = Seen::default();
            for (api, body) in replies {
                seen.count += 1;
                match (c.judge)(&api, &body) {
                    Verdict::Take => {
                        seen.taken = Some(body);
                        break;
                    }
                    Verdict::Wait => seen.last = Some(body),
                    Verdict::Stop => {
                        seen.last = Some(body);
                        seen.stopped = true;
                        break;
                    }
                }
            }
            Box::pin(async move { Ok(seen) })
        }
    }

    const OK: &str = r#"{"aweme_detail":{"aweme_id":"123456"},"status_code":0}"#;
    const BLOCKED: &str = "Blocked by ArgusSecurityPlugin Sign Invalid";

    fn api(id: &str) -> String {
        format!("https://www.douyin.com/aweme/v1/web/aweme/detail/?device_platform=webapp&aweme_id={id}&a_bogus=x")
    }

    /// 在网页里读：别的视频的详情不要；被拦 3 次就重开；第二次打开拿到了
    #[tokio::test]
    async fn page_retries_when_blocked() {
        let r = Arc::new(Scripted {
            pages: Mutex::new(vec![
                vec![(api("999999"), OK.into()), (api("123456"), BLOCKED.into()), (api("123456"), "".into()), (api("123456"), BLOCKED.into()), (api("123456"), OK.into())],
                vec![(api("999999"), OK.into()), (api("123456"), OK.into())],
            ]),
            opened: Mutex::new(vec![]),
            blocked: Mutex::new(vec![]),
        });
        let notes = Mutex::new(Vec::<String>::new());
        let note = |s: String| notes.lock().unwrap().push(s);
        let body = from_page(r.clone(), &note, "123456", "https://www.douyin.com/video/123456", ErrorCode::NeedVerify).await.unwrap();
        assert_eq!(body, OK);
        assert_eq!(r.opened.lock().unwrap().len(), 2);
        assert_eq!(notes.lock().unwrap().as_slice(), ["抖音网页这次没给出视频信息，重新打开再试一次"]);
    }

    /// 开了 3 次都没给：桌面端报「要验证」，无界面浏览器报「被拦」；原文里留着最后看到的回复
    #[tokio::test]
    async fn page_gives_up_after_three() {
        for code in [ErrorCode::NeedVerify, ErrorCode::Blocked] {
            let r = Arc::new(Scripted { pages: Mutex::new(vec![vec![(api("123456"), BLOCKED.into())], vec![], vec![]]), opened: Mutex::new(vec![]), blocked: Mutex::new(vec![]) });
            let Err(Miss::Failed(f)) = from_page(r.clone(), &quiet(), "123456", "https://www.douyin.com/video/123456", code).await else { panic!() };
            assert_eq!(f.code, code);
            assert!(f.raw.contains("after 3 tries") && f.raw.contains("Sign Invalid"), "{}", f.raw);
            assert_eq!(r.opened.lock().unwrap().len(), ATTEMPTS);
            // 中间那次照常加载签名脚本
            assert_eq!(r.blocked.lock().unwrap().as_slice(), [true, false, true]);
        }
    }

    /// 图集和视频一样，打开的是视频页的地址（/note/ 的网页不请求详情接口）
    #[test]
    fn which_page() {
        assert_eq!(page_url("7714497066131233706"), "https://www.douyin.com/video/7714497066131233706");
    }

    /// 都不行：说清楚这台机器上要什么，并从爬虫页补上标题、作者、封面
    #[tokio::test]
    async fn gives_up_with_known_info() {
        let (origin, _f) = sign::tests::serve().await;
        let http = reqwest::Client::new();
        let f = gave_up(&http, &origin, "7704278089505695333", false, false, &["Signed: detail: HTTP 403, Signature Not Found".into()]).await;
        assert_eq!(f.code, ErrorCode::Blocked);
        assert_eq!(f.message, "抖音没给出视频信息。这台机器上读抖音要 Captae 桌面端，或者带浏览器的服务器镜像");
        assert_eq!(f.site.as_deref(), Some("抖音"));
        assert!(f.raw.contains("Signature Not Found") && f.raw.contains("https://www.douyin.com/video/7704278089505695333"), "{}", f.raw);
        let k = f.known.unwrap();
        assert_eq!((k.title.as_deref(), k.uploader.as_deref(), k.duration), (Some("爬虫页上的标题"), Some("某位作者"), Some(93.0)));
        assert_eq!(k.thumbnail.as_deref(), Some("https://p3-pc-sign.douyinpic.com/cover~330.jpeg?a=1&b=2"));
        // 配了浏览器也不行：说法不一样；爬虫页读不到时照样报错，只是没有标题
        let f = gave_up(&http, "http://127.0.0.1:9", "7704278089505695333", true, true, &[]).await;
        assert_eq!(f.message, "抖音这次没给出视频信息，过一会儿再试；一直不行的话用 Captae 桌面端下");
        assert!(f.known.is_none() && f.raw.contains("/note/7704278089505695333"));
    }

    /// 整条走一遍：deno 签名取到详情，换算成视频和图集（不依赖真的抖音）
    #[tokio::test]
    async fn signed_detail_converts() {
        let Some(deno) = sign::tests::deno() else { return };
        let (origin, _f) = sign::tests::serve().await;
        let s = sign::tests::signer(&origin, deno, None);
        let body = s.fetch("7704278089505695333").await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        let info = super::super::to_info(&v, "https://www.douyin.com/video/7704278089505695333").unwrap();
        assert_eq!((info["id"].as_str(), info["title"].as_str()), (Some("7704278089505695333"), Some("假服务上的视频")));
        assert_eq!(info["formats"][0]["url"], "https://v3-dy-o.zjcdn.com/k1/");
        let body = s.fetch("9000001").await.unwrap();
        let g = super::super::to_gallery(&serde_json::from_str(&body).unwrap(), "https://www.douyin.com/note/9000001").unwrap();
        assert_eq!(g.items.len(), 2);
        assert!(g.items[0].url.ends_with("a.jpeg"));
    }
}
