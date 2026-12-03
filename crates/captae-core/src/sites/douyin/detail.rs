//! 抖音：取详情（「取详情」这一层；取到以后怎么换算见 `convert.rs`）。
//!
//! 要的是详情接口 `/aweme/v1/web/aweme/detail/?aweme_id=<编号>` 的回复原文。按这台机器上有什么依次试（[`ways`]）：
//!
//! 1. [`Via::Page`]：桌面端的隐藏网页（`webpage::reader()`）。打开视频页，接住网页自己请求到的详情。有它就只用它，和以前一样
//!
//! 网页自己的详情请求有时会被抖音拦下（回 `Blocked by ArgusSecurityPlugin Sign Invalid`，网页改播推荐流里别的视频）：
//! 2026-11-28 离屏连开 8 次被拦 3 次。被拦就重新打开，最多 [`ATTEMPTS`] 次；都不行按「要验证」报
//! （在登录窗口里打开一次抖音网页，那份存储里的状态会好一些，读取用的是同一份）。

use super::convert::usable;
use crate::errors::{self, ErrorCode, Failure};
use crate::sites::Cx;
use crate::tools::Toolbox;
use crate::tr;
use crate::webpage::{self, Capture, Reader, Verdict};
use std::sync::Arc;
use std::time::Duration;

/// 最多打开几次网页
pub const ATTEMPTS: usize = 3;
/// 每次最多等多久（网页 850 KB，详情一般几秒内就请求到了）
const PAGE_TIMEOUT: Duration = Duration::from_secs(20);
/// 同一个网页里被拦几次就不等了（网页自己会再请求四五次，然后改播推荐流）
const BLOCKED_ENOUGH: usize = 3;

/// 取详情的一种办法
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// 桌面端的隐藏网页
    Page,
}

/// 没取到
#[derive(Debug)]
pub enum Miss {
    /// 隐藏网页打不开：不归这里读，照旧交给 yt-dlp
    NoReader,
    /// 试过了，没给出详情
    Failed(Failure),
}

/// 这台机器上现在能用的取法，按先后。空的表示读不了抖音（手机端）
pub fn ways(_tools: &Toolbox) -> Vec<Via> {
    let mut v = vec![];
    if webpage::reader().is_some() {
        v.push(Via::Page);
    }
    v
}

/// 取一条视频或图集的详情，返回接口的回复原文（已经用 [`usable`] 看过）
pub async fn fetch(cx: &Cx<'_>, ways: &[Via], id: &str, note: bool) -> Result<String, Miss> {
    let mut last = Miss::NoReader;
    for via in ways {
        let res = match via {
            Via::Page => match webpage::reader() {
                Some(r) => from_page(r, cx, id, &page_url(id, note)).await,
                None => Err(Miss::NoReader),
            },
        };
        match res {
            Ok(body) => return Ok(body),
            Err(m) => last = m,
        }
    }
    Err(last)
}

/// 隐藏网页里打开哪个地址
fn page_url(id: &str, note: bool) -> String {
    if note {
        format!("https://www.douyin.com/note/{id}")
    } else {
        format!("https://www.douyin.com/video/{id}")
    }
}

/// 在网页里读：打开 `page`，接住网页自己请求到的这个编号的详情。被拦就重新打开，最多 [`ATTEMPTS`] 次
async fn from_page(reader: Arc<dyn Reader>, cx: &Cx<'_>, id: &str, page: &str) -> Result<String, Miss> {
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
        let seen = match reader.capture(Capture { url: page.to_string(), timeout: PAGE_TIMEOUT, judge }).await {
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
            (cx.req.note)(tr!("抖音网页这次没给出视频信息，重新打开再试一次"));
        }
    }
    let raw = format!("douyin page: no aweme detail after {ATTEMPTS} tries (last: {}): {page}", last.as_deref().map(|s| s.chars().take(120).collect::<String>()).unwrap_or_else(|| "no response".into()));
    Err(Miss::Failed(errors::by_code(ErrorCode::NeedVerify, page, raw)))
}
