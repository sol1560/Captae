//! Captae Engine 的站点解析：一个链接交给谁读。
//!
//! 每个站点一个模块，都实现 [`Site`]：认不认这个链接、读出信息、要不要登录、要不要网页环境。
//! [`probe`] 按 [`registry`] 的顺序依次问，第一个认这个链接、又读得出来的说了算；最后一个是 yt-dlp（[`YtDlp`]），什么链接都认。
//!
//! | 模块 | 认什么 | 怎么读 |
//! |---|---|---|
//! | [`channels`] | 微信视频号的分享链接 | 借 Captae 里登录的腾讯元宝解析 |
//! | [`xiaohongshu`] | 小红书图文笔记 | 带登录状态读笔记网页；视频笔记交回 yt-dlp |
//! | [`douyin`] | 抖音的视频、图集、分享短链 | 取详情（隐藏网页 / deno 签名 / 无界面浏览器）再换算 |
//! | [`douyin::live`] | 抖音的直播间 | 直播间网页自己的接口，不登录就能读 |
//! | [`threads`] | Threads 的帖子 | 读帖子网页里带的数据；不登录就能读 |
//! | [`bilibili`] | 哔哩哔哩 | 交给 yt-dlp，分 P 的地方、直播间的主播名字由它补上 |
//! | [`YtDlp`] | 其余所有 | yt-dlp |
//!
//! 站点解析的版本跟着 Captae（[`VERSION`]），不单独更新。新站点加一个模块、在 [`registry`] 里排到 yt-dlp 前面。

pub mod bilibili;
pub mod channels;
pub mod douyin;
pub mod threads;
pub mod xiaohongshu;

use crate::engine::ytdlp::{self, ProbeReq, Probed};
use crate::errors::{ErrorCode, Failure};
use crate::model::{Entry, PlaylistRef};
use crate::tools::Toolbox;
use crate::tr;
use futures_util::future::BoxFuture;

/// 站点解析的版本：跟着 Captae 走（设置里 Captae Engine 卡上「站点解析」那一行）
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// 读一个链接时，站点模块拿得到的东西
pub struct Cx<'a> {
    pub tools: &'a Toolbox,
    pub http: &'a reqwest::Client,
    pub req: &'a ProbeReq<'a>,
}

/// 要不要登录
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// 不登录就能读
    No,
    /// 不登录也能读，带上登录状态能读到更多（会员清晰度、私密的内容）
    Optional,
    /// 一定要 Captae 里有这个网站的登录状态。名字是 `login.rs` 的站点名（中文原文）
    Required(&'static str),
}

/// 要不要网页环境
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Env {
    /// 只发普通的请求
    Plain,
    /// 要能执行网页脚本：桌面端的隐藏网页、附带的 deno、无界面浏览器，有一样就行（[`Site::ready`] 说这台机器上有没有）
    Script,
}

/// 一个站点的解析
pub trait Site: Send + Sync {
    /// 模块的名字（日志、测试用）
    fn key(&self) -> &'static str;

    /// 认不认这个链接。只看链接本身，不联网
    fn matches(&self, url: &str) -> bool;

    /// 要不要登录
    fn login(&self) -> Login {
        Login::No
    }

    /// 要不要网页环境
    fn env(&self) -> Env {
        Env::Plain
    }

    /// 这台机器上现在读不读得了（要网页环境的站点：有没有任何一种可用）。读不了的照旧交给后面的模块
    fn ready(&self, _tools: &Toolbox) -> bool {
        true
    }

    /// 用户给的链接原样交给它（不先拆跳转包装、不理顺）。视频号的分享链接要原样交给元宝
    fn raw(&self) -> bool {
        false
    }

    /// 读出信息。None：这条不归我读（比如小红书的视频笔记），接着问后面的模块
    fn probe<'a>(&'a self, cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>>;

    /// 交回给后面的模块以后读失败了：这个站点的链接要不要换个说法（小红书图文：yt-dlp 只会说「图片帖」，其实是要登录）
    fn retell(&self, _url: &str, f: Failure) -> Failure {
        f
    }

    // ---- 交给 yt-dlp 读的站点，在 yt-dlp 前后补上的几样（B 站分 P） ----

    /// 交给 yt-dlp 时把这个链接当列表读（不加 `--no-playlist`）
    fn keeps_playlist(&self, _url: &str) -> bool {
        false
    }

    /// yt-dlp 读到的是单个视频：它属于哪个列表
    fn playlist_of<'a>(&'a self, _http: &'a reqwest::Client, _url: &'a str) -> BoxFuture<'a, Option<PlaylistRef>> {
        Box::pin(async { None })
    }

    /// yt-dlp 读到的是列表：给各条补上名字、时长、封面
    fn name_entries<'a>(&'a self, _http: &'a reqwest::Client, _url: &'a str, _entries: &'a mut [Entry]) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

/// yt-dlp：最后一个，什么链接都认
pub struct YtDlp;

impl Site for YtDlp {
    fn key(&self) -> &'static str {
        "yt-dlp"
    }

    fn matches(&self, _url: &str) -> bool {
        true
    }

    fn login(&self) -> Login {
        Login::Optional
    }

    fn probe<'a>(&'a self, cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
        Box::pin(async move { Some(ytdlp::probe_generic(cx, url).await) })
    }
}

/// 登记表，按先后问。yt-dlp 一定是最后一个
pub fn registry() -> &'static [&'static dyn Site] {
    static SITES: [&dyn Site; 7] = [&channels::Channels, &xiaohongshu::Xiaohongshu, &douyin::Douyin, &douyin::live::DouyinLive, &threads::Threads, &bilibili::Bilibili, &YtDlp];
    &SITES
}

/// 专门认这个链接的站点模块（不算 yt-dlp）
pub fn site_for(url: &str) -> Option<&'static dyn Site> {
    registry().iter().copied().find(|s| s.key() != YtDlp.key() && s.matches(url))
}

/// 交给 yt-dlp 时这个链接要不要当列表读
pub fn keeps_playlist(url: &str) -> bool {
    site_for(url).is_some_and(|s| s.keeps_playlist(url))
}

/// yt-dlp 读到单个视频以后：站点说它属于哪个列表
pub async fn playlist_of(http: &reqwest::Client, url: &str) -> Option<PlaylistRef> {
    site_for(url)?.playlist_of(http, url).await
}

/// yt-dlp 读到列表以后：站点给各条补上名字
pub async fn name_entries(http: &reqwest::Client, url: &str, entries: &mut [Entry]) {
    if let Some(s) = site_for(url) {
        s.name_entries(http, url, entries).await;
    }
}

/// 读一个链接：按登记表依次问
pub async fn probe(tools: &Toolbox, http: &reqwest::Client, r: &ProbeReq<'_>) -> Result<Probed, Failure> {
    let cx = Cx { tools, http, req: r };
    match ask(registry(), &cx).await {
        Ok(v) => Ok(v),
        Err(f) => Err(registry().iter().filter(|s| s.matches(r.url)).fold(f, |f, s| s.retell(r.url, f))),
    }
}

async fn ask(sites: &[&dyn Site], cx: &Cx<'_>) -> Result<Probed, Failure> {
    let r = cx.req;
    // 要原样链接的先问
    for s in sites.iter().filter(|s| s.raw() && s.matches(r.url) && s.ready(cx.tools)) {
        if let Some(res) = s.probe(cx, r.url).await {
            return res;
        }
    }
    // 跳转包装先拆开：YouTube 的 /redirect?q=、lnkd.in 的提示页……（FIXES 第 11 项）
    let start = match crate::detect::unwrap_remote(cx.http, r.url).await {
        Some(t) => {
            (r.note)(tr!("这是跳转链接，目标是 {target}", target = t));
            t
        }
        None => crate::detect::canonical(r.url),
    };
    // 拆出来的不是原来查过的那条：再查一次（要拦内网时才查）
    if start != r.url {
        crate::net::guard_url(cx.tools, &start).await.map_err(|e| crate::errors::from_anyhow(&e, &start))?;
    }
    for s in sites.iter().filter(|s| !s.raw() && s.matches(&start) && s.ready(cx.tools)) {
        if let Some(res) = s.probe(cx, &start).await {
            tracing::debug!("站点解析：{} 读了 {start}", s.key());
            return res;
        }
    }
    // 登记表最后一个是 yt-dlp，什么都认，到不了这里
    Err(Failure::new(ErrorCode::Unknown, tr!("没有能读这个链接的模块"), format!("no site module answered: {start}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn registry_order() {
        let keys: Vec<&str> = registry().iter().map(|s| s.key()).collect();
        assert_eq!(keys, ["channels", "xiaohongshu", "douyin", "douyin-live", "threads", "bilibili", "yt-dlp"]);
        // yt-dlp 什么都认，所以一定排最后；只有视频号要原样的链接
        assert!(registry().last().unwrap().matches("https://example.com/whatever"));
        assert_eq!(registry().iter().filter(|s| s.raw()).map(|s| s.key()).collect::<Vec<_>>(), ["channels"]);
    }

    #[test]
    fn who_matches() {
        let who = |u: &str| site_for(u).map(|s| s.key());
        assert_eq!(who("https://weixin.qq.com/sph/AbCdEf"), Some("channels"));
        assert_eq!(who("https://channels.weixin.qq.com/web/pages/feed?eid=x"), Some("channels"));
        assert_eq!(who("https://www.xiaohongshu.com/explore/6b07ec1b000000002303f531?xsec_token=AB"), Some("xiaohongshu"));
        assert_eq!(who("https://xhslink.com/a/AbCd"), Some("xiaohongshu"));
        assert_eq!(who("https://www.douyin.com/video/7693510493986868901"), Some("douyin"));
        assert_eq!(who("https://www.douyin.com/note/7442153377129139491"), Some("douyin"));
        assert_eq!(who("https://v.douyin.com/AbCd1234/"), Some("douyin"));
        assert_eq!(who("https://www.threads.net/@nasa/post/Df-IxZ8AgOO"), Some("threads"));
        assert_eq!(who("https://www.threads.com/@nasa"), None);
        assert_eq!(who("https://www.bilibili.com/video/BV1xx411c7mD"), Some("bilibili"));
        assert_eq!(who("https://b23.tv/AbCdEf"), Some("bilibili"));
        assert_eq!(who("https://live.douyin.com/747833069881"), Some("douyin-live"));
        // 别的网站：没有专门的模块，交给 yt-dlp
        assert_eq!(who("https://www.youtube.com/watch?v=jNQXAC9IVRw"), None);
        // 登录和网页环境
        let by = |k: &str| *registry().iter().find(|s| s.key() == k).unwrap();
        assert_eq!(by("channels").login(), Login::Required("腾讯元宝"));
        assert_eq!(by("xiaohongshu").login(), Login::Required("小红书"));
        assert_eq!(by("douyin").login(), Login::No);
        assert_eq!(by("douyin").env(), Env::Script);
        assert_eq!(by("bilibili").env(), Env::Plain);
        // B 站分 P：没写 ?p= 的当列表读
        assert!(keeps_playlist("https://www.bilibili.com/video/BV1xx411c7mD"));
        assert!(!keeps_playlist("https://www.bilibili.com/video/BV1xx411c7mD?p=2"));
        assert!(!keeps_playlist("https://www.youtube.com/watch?v=jNQXAC9IVRw"));
    }

    /// 测试用的站点：记下被问了几次
    struct Fake {
        key: &'static str,
        host: &'static str,
        raw: bool,
        ready: bool,
        /// None：不归我读；Some(Ok)：读出一个列表（标题是模块名加链接）；Some(Err)：读失败
        answer: Option<bool>,
        asked: AtomicUsize,
    }

    impl Fake {
        fn new(key: &'static str, host: &'static str, answer: Option<bool>) -> Fake {
            Fake { key, host, raw: false, ready: true, answer, asked: AtomicUsize::new(0) }
        }
    }

    impl Site for Fake {
        fn key(&self) -> &'static str {
            self.key
        }
        fn matches(&self, url: &str) -> bool {
            self.host.is_empty() || url.contains(self.host)
        }
        fn ready(&self, _tools: &Toolbox) -> bool {
            self.ready
        }
        fn raw(&self) -> bool {
            self.raw
        }
        fn probe<'a>(&'a self, _cx: &'a Cx<'a>, url: &'a str) -> BoxFuture<'a, Option<Result<Probed, Failure>>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let res = self.answer.map(|ok| match ok {
                true => Ok(Probed::List { title: Some(format!("{}|{url}", self.key)), entries: vec![], id: None }),
                false => Err(Failure::new(ErrorCode::Unavailable, "没了", self.key)),
            });
            Box::pin(async move { res })
        }
    }

    async fn run(sites: &[&dyn Site], url: &str) -> Result<String, Failure> {
        let headers = BTreeMap::new();
        let note = |_: String| {};
        let r = ProbeReq { url, headers: &headers, item: None, record_live: false, note: &note, auth: None, extra: vec![] };
        let (tools, http) = (Toolbox::default(), reqwest::Client::new());
        let cx = Cx { tools: &tools, http: &http, req: &r };
        ask(sites, &cx).await.map(|p| match p {
            Probed::List { title, .. } => title.unwrap_or_default(),
            _ => String::new(),
        })
    }

    /// 按登记表依次问：不认的不问，认了但说「不归我」的接着往下问，读出来或者读失败的说了算
    #[tokio::test]
    async fn asks_in_order() {
        let a = Fake::new("a", "a.example", Some(true));
        let pass = Fake::new("pass", "b.example", None);
        let fail = Fake::new("fail", "c.example", Some(false));
        let last = Fake::new("last", "", Some(true));
        let sites: [&dyn Site; 4] = [&a, &pass, &fail, &last];
        assert_eq!(run(&sites, "https://a.example/1").await.unwrap(), "a|https://a.example/1");
        assert_eq!((a.asked.load(Ordering::SeqCst), last.asked.load(Ordering::SeqCst)), (1, 0));
        // 认这个链接、但说不归它读：落到最后一个
        assert_eq!(run(&sites, "https://b.example/1").await.unwrap(), "last|https://b.example/1");
        assert_eq!((pass.asked.load(Ordering::SeqCst), last.asked.load(Ordering::SeqCst)), (1, 1));
        // 读失败也是答案，不再往下问
        assert_eq!(run(&sites, "https://c.example/1").await.unwrap_err().raw, "fail");
        assert_eq!(last.asked.load(Ordering::SeqCst), 1);
        // 谁都不认：最后一个
        assert_eq!(run(&sites, "https://d.example/1").await.unwrap(), "last|https://d.example/1");
        assert_eq!((a.asked.load(Ordering::SeqCst), pass.asked.load(Ordering::SeqCst), fail.asked.load(Ordering::SeqCst)), (1, 1, 1));
    }

    /// 这台机器上读不了的（没有网页环境）不问；要原样链接的排在理顺链接之前，拿到的是没理顺的链接
    #[tokio::test]
    async fn not_ready_and_raw() {
        let mut off = Fake::new("off", "a.example", Some(true));
        off.ready = false;
        let mut raw = Fake::new("raw", "raw.example", Some(true));
        raw.raw = true;
        let last = Fake::new("last", "", Some(true));
        let sites: [&dyn Site; 3] = [&off, &raw, &last];
        assert_eq!(run(&sites, "https://a.example/1").await.unwrap(), "last|https://a.example/1");
        assert_eq!(off.asked.load(Ordering::SeqCst), 0);
        // 理顺会去掉 B 站地址里的语言前缀；要原样链接的模块拿到的还带着
        let u = "https://www.bilibili.com/zh-Hans/video/BV1xx411c7mD?from=raw.example";
        assert_eq!(run(&sites, u).await.unwrap(), format!("raw|{u}"));
        assert_ne!(crate::detect::canonical(u), u);
    }
}
