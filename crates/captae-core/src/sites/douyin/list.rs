//! 抖音的合集（`/collection/<编号>`）：列出来让用户选着下（2026-12-30）。
//!
//! 用取详情的那套签名（`sign.rs`）一页一页请求网页自己用的接口，所以要有 deno（安装包自带）；没有 deno 的机器上不归这里读。
//! 接口是 `/aweme/v1/web/mix/aweme/`，不登录就能翻到底，一页最多 15 条（真机上 210 条的合集全列出来了）。
//!
//! 作者主页（`/user/<编号>`）读不了：它的接口 `/aweme/v1/web/aweme/post/` 用这套签名回空（同一台机器上合集是好的），
//! 网页自己的请求还多一个 `a_bogus` 签名，而且不登录也只给最新的二十来条。所以直接说清楚换哪种办法，不去请求。

use super::convert::title_of;
use super::sign::{self, Ask};
use super::{host_of, under};
use crate::engine::ytdlp::{Probed, MAX_ENTRIES};
use crate::errors::{self, ErrorCode, Failure};
use crate::model::{Entry, PlaylistRef};
use crate::sites::Cx;
use crate::tr;
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

/// 取访客 cookie 时打开的 light 页：列表没有现成的视频编号，用一条固定的（只要它发的 cookie，视频在不在都行）
const LIGHT: &str = "7693510493986868901";
/// 两页之间歇一下
const BREATH: Duration = Duration::from_millis(300);

/// 哪一种列表
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum List {
    /// 合集的编号
    Mix(String),
    /// 作者的 sec_uid
    User(String),
}

impl List {
    /// 只看链接：是不是合集、作者主页。主页里点开了一个视频的（`?modal_id=`）是那个视频，不算
    pub fn of(url: &str) -> Option<List> {
        let (h, u) = host_of(url)?;
        if !(under(&h, "douyin.com") || under(&h, "iesdouyin.com")) || h == "live.douyin.com" || h == "v.douyin.com" || super::video_id(url).is_some() {
            return None;
        }
        let segs: Vec<&str> = u.path_segments()?.filter(|x| !x.is_empty()).collect();
        let digits = |s: &str| s.len() >= 6 && s.chars().all(|c| c.is_ascii_digit());
        match segs.as_slice() {
            ["collection", id, ..] | ["mix", "detail", id, ..] | ["share", "mix", "detail", id, ..] if digits(id) => Some(List::Mix(id.to_string())),
            ["user", id, ..] | ["share", "user", id, ..] if id.len() >= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') => Some(List::User(id.to_string())),
            _ => None,
        }
    }
}

fn page_of(id: &str) -> String {
    format!("/collection/{id}")
}

fn ask(id: &str, cursor: u64) -> Ask<'static> {
    let query = vec![("mix_id", id.to_string()), ("cursor", cursor.to_string()), ("count", "20".into())];
    Ask { what: "list", light: LIGHT, page: page_of(id), path: "/aweme/v1/web/mix/aweme/", query, ok: usable }
}

/// 列表接口的回复能不能用：没被拦、状态是 0（翻过头的也是 0，只是没有条目）
fn usable(body: &str) -> bool {
    serde_json::from_str::<Value>(body).is_ok_and(|v| v.get("status_code").and_then(Value::as_i64) == Some(0))
}

fn text(v: &Value, path: &str) -> Option<String> {
    v.pointer(path).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_string)
}

/// 一条作品 → 列表里的一条
fn entry(a: &Value, n: u32) -> Option<Entry> {
    let id = text(a, "/aweme_id")?;
    let album = a.get("images").and_then(Value::as_array).is_some_and(|x| !x.is_empty());
    Some(Entry {
        title: title_of(&text(a, "/desc").unwrap_or_default(), &id),
        dur: a.pointer("/video/duration").and_then(Value::as_f64).filter(|d| *d > 0.0 && !album).map(|d| d / 1000.0),
        thumb: text(a, "/video/cover/url_list/0").or_else(|| text(a, "/images/0/url_list/0")),
        url: format!("https://www.douyin.com/{}/{id}", if album { "note" } else { "video" }),
        id,
        n,
        item: None,
    })
}

/// 详情里写着这个视频在哪个合集
pub fn mix_of(detail: &Value) -> Option<PlaylistRef> {
    let m = detail.pointer("/aweme_detail/mix_info")?;
    let id = text(m, "/mix_id")?;
    let n = |k: &str| m.pointer(k).and_then(Value::as_u64).map(|x| x as u32).filter(|x| *x > 0);
    let count = n("/statis/updated_to_episode");
    (count != Some(1)).then(|| PlaylistRef { url: format!("https://www.douyin.com/collection/{id}"), id, count, index: n("/statis/current_episode"), title: text(m, "/mix_name") })
}

/// 读合集；作者主页直接说读不了。没有 deno 时返回 None（交给后面的模块）
pub async fn probe(cx: &Cx<'_>, list: &List) -> Option<Result<Probed, Failure>> {
    let id = match list {
        List::Mix(id) => id,
        List::User(id) => return Some(Err(no_user_page(id))),
    };
    let signer = sign::Signer::new(cx.tools, cx.http)?;
    Some(read(&signer, id, cx.req.note).await)
}

fn no_user_page(id: &str) -> Failure {
    let page = format!("https://www.douyin.com/user/{id}");
    let mut f = Failure::new(ErrorCode::Unsupported, tr!("抖音的作者主页列不出作品。作者建了合集的，粘合集的链接能整个下；没有合集的，可以一次粘好几个视频链接"), format!("douyin user page is not supported: {page}"));
    f.site = errors::site_name(&page).map(str::to_string);
    f
}

async fn read(signer: &sign::Signer, id: &str, note: &(dyn Fn(String) + Send + Sync)) -> Result<Probed, Failure> {
    let page = format!("https://www.douyin.com{}", page_of(id));
    let (mut entries, mut seen, mut cursor, mut title) = (Vec::<Entry>::new(), HashSet::new(), 0u64, None);
    // 还有、但没拿到的原因
    let mut cut: Option<String> = None;
    while entries.len() < MAX_ENTRIES as usize {
        let body = match signer.get(&ask(id, cursor)).await {
            Ok(b) => b,
            // 第一页就读不到是失败；翻到一半读不到，把已经拿到的给用户
            Err(e) if entries.is_empty() => {
                let mut f = Failure::new(ErrorCode::Blocked, tr!("抖音这次没给出列表，过一会儿再试"), format!("douyin list: {e}: {page}"));
                f.site = errors::site_name(&page).map(str::to_string);
                return Err(f);
            }
            Err(e) => {
                cut = Some(e);
                break;
            }
        };
        let v: Value = serde_json::from_str(&body).unwrap_or_default();
        let got = v.get("aweme_list").and_then(Value::as_array).cloned().unwrap_or_default();
        title = title.or_else(|| got.first().and_then(|a| text(a, "/mix_info/mix_name")));
        let before = entries.len();
        for a in &got {
            if let Some(e) = entry(a, entries.len() as u32 + 1).filter(|e| seen.insert(e.id.clone())) {
                entries.push(e);
            }
        }
        let next = v.get("cursor").and_then(Value::as_u64).unwrap_or(0);
        if entries.len() == before {
            // 上一页说还有、这一页却是空的
            if !entries.is_empty() {
                cut = Some("empty page".into());
            }
            break;
        }
        if v.get("has_more").and_then(Value::as_i64) != Some(1) {
            break;
        }
        if next == cursor {
            // 说还有，却没给下一页从哪开始
            cut = Some("cursor did not move".into());
            break;
        }
        cursor = next;
        if signer.origin == sign::ORIGIN {
            tokio::time::sleep(BREATH).await;
        }
    }
    entries.truncate(MAX_ENTRIES as usize);
    if entries.is_empty() {
        return Err(errors::by_code(ErrorCode::NoMedia, &page, format!("douyin list: no items: {page}")));
    }
    if let Some(why) = cut {
        tracing::info!("抖音列表 {page}：只读到 {} 条（{why}）", entries.len());
        note(tr!("读到第 {n} 个以后抖音没再给，先列出这些", n = entries.len()));
    }
    Ok(Probed::List { title, entries, id: Some(id.to_string()) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn links() {
        let uid = "MS4wLjABAAAAewsSbv0bddnbVLaZQDb0_HMJ3KmST37BomJ9hQ84c6U";
        for u in ["https://www.douyin.com/collection/7578784491183802387", "https://www.iesdouyin.com/share/mix/detail/7578784491183802387/?from=x", "https://www.douyin.com/mix/detail/7578784491183802387"] {
            assert_eq!(List::of(u), Some(List::Mix("7578784491183802387".into())), "{u}");
        }
        assert_eq!(List::of(&format!("https://www.douyin.com/user/{uid}?from_tab_name=main")), Some(List::User(uid.into())));
        assert_eq!(List::of(&format!("https://www.iesdouyin.com/share/user/{uid}")), Some(List::User(uid.into())));
        // 主页里点开的视频是那个视频；自己的主页（要登录）、单个视频、短链、直播都不是
        for u in [&format!("https://www.douyin.com/user/{uid}?modal_id=7693510493986868901"), "https://www.douyin.com/user/self", "https://www.douyin.com/video/7693510493986868901", "https://v.douyin.com/AbCd/", "https://live.douyin.com/747833069881", "https://www.tiktok.com/collection/7578784491183802387"] {
            assert_eq!(List::of(u), None, "{u}");
        }
    }

    #[test]
    fn mix_in_detail() {
        let d = |n: u32| serde_json::json!({"aweme_detail": {"aweme_id": "1", "mix_info": {"mix_id": "7578784491183802387", "mix_name": "俯卧撑", "statis": {"current_episode": 197, "updated_to_episode": n}}}});
        let p = mix_of(&d(210)).unwrap();
        assert_eq!((p.url.as_str(), p.count, p.index, p.title.as_deref()), ("https://www.douyin.com/collection/7578784491183802387", Some(210), Some(197), Some("俯卧撑")));
        // 只有它自己的合集、没有合集
        assert!(mix_of(&d(1)).is_none());
        assert!(mix_of(&serde_json::json!({"aweme_detail": {"aweme_id": "1"}})).is_none());
    }

    #[test]
    fn albums() {
        let e = entry(&serde_json::json!({"aweme_id": "9", "desc": "", "video": {"duration": 0}, "images": [{"url_list": ["https://p3/a.webp"]}]}), 4).unwrap();
        assert_eq!((e.url.as_str(), e.thumb.as_deref(), e.dur, e.n), ("https://www.douyin.com/note/9", Some("https://p3/a.webp"), None, 4));
    }

    /// 合集翻到底；第二页是空的，把第一页给出来并说一句；空的合集报「没有视频」；作者主页不请求
    #[tokio::test]
    async fn reads_pages() {
        let Some(deno) = sign::tests::deno() else { return };
        let (origin, _f) = sign::tests::serve().await;
        let s = sign::tests::signer(&origin, deno, None);
        let notes = Mutex::new(Vec::<String>::new());
        let note = |x: String| notes.lock().unwrap().push(x);
        let Ok(Probed::List { title, entries, id }) = read(&s, "7000000000", &note).await else { panic!() };
        assert_eq!((title.as_deref(), id.as_deref()), (Some("测试合集"), Some("7000000000")));
        assert_eq!(entries.iter().map(|e| (e.n, e.url.as_str())).collect::<Vec<_>>(), (1..=5).map(|n| (n, ["", "https://www.douyin.com/video/7700000001", "https://www.douyin.com/video/7700000002", "https://www.douyin.com/video/7700000003", "https://www.douyin.com/video/7700000004", "https://www.douyin.com/video/7700000005"][n as usize])).collect::<Vec<_>>());
        assert_eq!(entries[1].dur, Some(18.0));
        assert!(notes.lock().unwrap().is_empty());
        let Ok(Probed::List { title, entries, .. }) = read(&s, "7000000002", &note).await else { panic!() };
        assert_eq!((title.as_deref(), entries.len()), (Some("测试合集"), 2));
        assert_eq!(notes.lock().unwrap().len(), 1);
        // 说还有，翻页的位置却没动：同样说一句
        let Ok(Probed::List { entries, .. }) = read(&s, "7000000003", &note).await else { panic!() };
        assert_eq!((entries.len(), notes.lock().unwrap().len()), (2, 2));
        assert_eq!(read(&s, "7000000001", &note).await.unwrap_err().code, ErrorCode::NoMedia);
        assert_eq!(no_user_page("MS4wLjABAAAAexampleexample").code.action(), "use_extension");
    }
}
