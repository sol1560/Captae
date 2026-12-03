//! 抖音：详情怎么都取不到时，从给搜索引擎看的网页里补上标题、作者、封面。
//!
//! 用搜索引擎爬虫的 User-Agent 请求视频页，抖音回一份带 `ld+json` 的网页（2026-12-03，S5 的 A 路）：
//! 视频是 `VideoObject`（name、thumbnailUrl、duration），图集是 `article`（headline、image），作者在 `BreadcrumbList` 的第 2 项。
//! 里面**没有视频地址**，所以只能用来让失败的任务有标题和封面，不能用来下载。

use crate::errors::Known;
use serde_json::Value;
use std::time::Duration;

/// 百度爬虫的 User-Agent
const SPIDER_UA: &str = "Mozilla/5.0 (compatible; Baiduspider/2.0; +http://www.baidu.com/search/spider.html)";
const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_PAGE: usize = 2 * 1024 * 1024;

/// 请求一次爬虫页，读出知道的信息。读不到（超时、网页里没有）就是 None，不算错
pub async fn known(http: &reqwest::Client, origin: &str, id: &str, note: bool) -> Option<Known> {
    let url = format!("{origin}/{}/{id}", if note { "note" } else { "video" });
    let read = async {
        let mut r = http.get(&url).header("User-Agent", SPIDER_UA).header("Accept-Language", "zh-CN,zh;q=0.9").send().await.ok()?;
        let mut buf: Vec<u8> = Vec::new();
        while let Some(c) = r.chunk().await.ok()? {
            if buf.len() + c.len() > MAX_PAGE {
                break;
            }
            buf.extend_from_slice(&c);
        }
        Some(String::from_utf8_lossy(&buf).to_string())
    };
    let html = tokio::time::timeout(TIMEOUT, read).await.ok()??;
    parse(&html, id)
}

/// 网页里的 `ld+json` → 知道的信息。一样都没有时是 None
pub fn parse(html: &str, id: &str) -> Option<Known> {
    static LD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r#"(?s)<script\b[^>]*application/ld\+json[^>]*>(.*?)</script>"#).unwrap());
    let mut k = Known::default();
    for m in LD.captures_iter(html) {
        let Ok(v) = serde_json::from_str::<Value>(m[1].trim()) else { continue };
        let s = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|x| !x.is_empty());
        // 一个地址，或者一组地址里的第一个
        let first = |key: &str| v.get(key).and_then(|x| x.as_str().or_else(|| x.get(0)?.as_str())).filter(|u| u.starts_with("https://") || u.starts_with("http://")).map(|u| u.replace("&amp;", "&"));
        match s("@type").unwrap_or("").to_ascii_lowercase().as_str() {
            "videoobject" => {
                // 「标题 #话题 - 抖音」
                k.title = k.title.or_else(|| s("name").map(|n| n.trim_end_matches("- 抖音").trim().to_string()));
                k.thumbnail = k.thumbnail.or_else(|| first("thumbnailUrl"));
                k.duration = k.duration.or_else(|| s("duration").and_then(iso_seconds));
            }
            "article" => {
                k.title = k.title.or_else(|| s("headline").or_else(|| s("articleBody")).map(str::to_string));
                k.thumbnail = k.thumbnail.or_else(|| first("image"));
            }
            "breadcrumblist" => {
                let author = v.get("itemListElement").and_then(Value::as_array).and_then(|l| l.iter().find(|i| i.get("position").and_then(Value::as_i64) == Some(2))).and_then(|i| i.get("name")).and_then(Value::as_str);
                k.uploader = k.uploader.or_else(|| author.map(str::trim).filter(|a| !a.is_empty()).map(str::to_string));
            }
            _ => {}
        }
    }
    // 标题和正常读到时一样：从第一个话题处截断
    k.title = k.title.filter(|t| !t.is_empty()).map(|t| super::convert::title_of(&t, id));
    (k.title.is_some() || k.uploader.is_some() || k.thumbnail.is_some()).then_some(k)
}

/// `PT0H1M33S` → 93 秒
fn iso_seconds(s: &str) -> Option<f64> {
    let t = s.strip_prefix("PT")?;
    let (mut total, mut num) = (0f64, String::new());
    for c in t.chars() {
        match c {
            '0'..='9' | '.' => num.push(c),
            'H' | 'M' | 'S' => {
                let n: f64 = num.parse().ok()?;
                total += n * match c {
                    'H' => 3600.0,
                    'M' => 60.0,
                    _ => 1.0,
                };
                num.clear();
            }
            _ => return None,
        }
    }
    (total > 0.0).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_page() {
        let html = r#"<head><script data-rh="true" type="application/ld+json" nonce="tGtK">{
          "@context": "https://schema.org", "@type": "BreadcrumbList",
          "itemListElement": [{"@type": "ListItem", "position": 1, "name": "抖音", "item": "https://www.douyin.com"},
            {"@type": "ListItem", "position": 2, "name": "某位作者", "item": "https://www.douyin.com/user/x"},
            {"@type": "ListItem", "position": 3, "name": "视频作品", "item": "https://www.douyin.com/video/7704278089505695333"}]
        }</script>
        <script data-rh="true" type="application/ld+json">{"@context":"https://schema.org","@type":"VideoObject","name":"这首歌的频率太快了，就像逝去的青春 #夜间巡航 #钢琴 - 抖音","description":"…","thumbnailUrl":["https://p3-pc-sign.douyinpic.com/a~330.jpeg?biz_tag=pcweb_cover&amp;x-expires=2111598000","https://p9-pc-sign.douyinpic.com/b.jpeg"],"uploadDate":"2026-11-04T19:33:46+08:00Z","duration":"PT0H1M33S","width":"undefined"}</script></head>"#;
        let k = parse(html, "7704278089505695333").unwrap();
        assert_eq!(k.title.as_deref(), Some("这首歌的频率太快了，就像逝去的青春"));
        assert_eq!(k.uploader.as_deref(), Some("某位作者"));
        assert_eq!(k.thumbnail.as_deref(), Some("https://p3-pc-sign.douyinpic.com/a~330.jpeg?biz_tag=pcweb_cover&x-expires=2111598000"));
        assert_eq!(k.duration, Some(93.0));
    }

    #[test]
    fn note_page_and_nothing() {
        let html = r#"<script type="application/ld+json" data-rh="true">{"@type":"article","url":"https://www.douyin.com/note/7714497066131233706","headline":"三年级上册英语第六单元测试卷#英语专项练习题","image":["https://p3-pc-sign.douyinpic.com/1.webp","https://p3-pc-sign.douyinpic.com/2.webp"]}</script>"#;
        let k = parse(html, "7714497066131233706").unwrap();
        assert_eq!(k.title.as_deref(), Some("三年级上册英语第六单元测试卷"));
        assert_eq!(k.thumbnail.as_deref(), Some("https://p3-pc-sign.douyinpic.com/1.webp"));
        assert_eq!((k.uploader, k.duration), (None, None));
        // 脚本验证页、坏的 JSON：什么都没有
        assert!(parse("<html><body>验证</body></html>", "1").is_none());
        assert!(parse(r#"<script type="application/ld+json">{not json</script>"#, "1").is_none());
        assert_eq!(iso_seconds("PT1H2M3S"), Some(3723.0));
        assert_eq!(iso_seconds("PT5S"), Some(5.0));
        assert_eq!(iso_seconds("1:33"), None);
    }
}
