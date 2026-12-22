//! 图集（2026-11-30，参考 sdown）：小红书图文笔记、抖音图集，一条帖子里的几张图（有的带实况的小视频）。
//! 读取时（xiaohongshu.rs、douyin.rs）认出来是图集，交给这里一张一张下。

use serde::{Deserialize, Serialize};

/// 图集里的一张
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// 原图地址
    pub url: String,
    /// 备用地址：原图下不了、或者原图是 HEIC 时用（小红书是同尺寸的 JPEG）
    pub alt: Option<String>,
    /// 实况图的那段小视频
    pub live: Option<String>,
}

/// 一条图集帖子
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gallery {
    pub title: String,
    pub author: Option<String>,
    /// 帖子的网页地址（素材库里每张的来源）
    pub page: String,
    /// 网站名（原文，给人看时翻译）
    pub site: String,
    /// 下图时带的来源头
    pub referer: String,
    pub items: Vec<Item>,
}

impl Gallery {
    /// 有几张是实况
    pub fn live_count(&self) -> usize {
        self.items.iter().filter(|i| i.live.is_some()).count()
    }
}

/// 一次同时下几张
const PARALLEL: usize = 3;
/// 每张最多试几次
const TRIES: u32 = 3;

/// 一张下好了：图（和实况的视频）
#[derive(Debug, Clone, PartialEq)]
pub struct Got {
    pub image: std::path::PathBuf,
    pub live: Option<std::path::PathBuf>,
}

/// 第 k 张（从 0 开始）的文件名主干：01、02……一共超过 99 张时 001
pub fn stem(k: usize, n: usize) -> String {
    let w = n.to_string().len().max(2);
    format!("{:0w$}", k + 1)
}

/// 按文件头认图片格式（服务器给的类型常常是 application/octet-stream）
pub fn image_ext(head: &[u8]) -> Option<&'static str> {
    match head {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        [s0, s1, s2, s3, b'f', b't', b'y', b'p', rest @ ..] if rest.len() >= 4 => {
            // 兼容品牌在主品牌、版本号后面，到 ftyp 盒子结束
            let end = (u32::from_be_bytes([*s0, *s1, *s2, *s3]) as usize).min(head.len());
            let compat: &[u8] = if end > 16 { &head[16..end] } else { &[] };
            let has = |b: &[u8]| compat.chunks(4).any(|c| c == b);
            match &rest[..4] {
                b"avif" | b"avis" => Some("avif"),
                b"mif1" | b"msf1" if has(b"avif") || has(b"avis") => Some("avif"),
                b"heic" | b"heix" | b"hevc" | b"heim" | b"heis" | b"mif1" | b"msf1" => Some("heic"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// 这一张已经下过了（上次下好、这次重试只下缺的）：同名主干、不是空文件、不是没下完的
pub fn existing(dir: &std::path::Path, stem: &str) -> Option<std::path::PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let want: Option<u64> = stem.parse().ok();
    rd.flatten().map(|e| e.path()).find(|p| {
        // 按编号认：张数跨过 99、100 时位数变了（01 → 001）也是同一张
        p.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s == stem || (want.is_some() && s.parse::<u64>().ok() == want))
            && p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e, "jpg" | "png" | "gif" | "webp" | "heic" | "avif"))
            && std::fs::metadata(p).is_ok_and(|m| m.len() > 0)
    })
}

/// 下一个地址到 `dir/<stem>.<按内容认的扩展名>`；先写 `.part`，下完再改名。返回文件路径和字节数
async fn fetch(http: &reqwest::Client, url: &str, referer: &str, cookie: Option<String>, dir: &std::path::Path, stem: &str, ext_of: fn(&[u8]) -> Option<&'static str>) -> anyhow::Result<(std::path::PathBuf, u64)> {
    use anyhow::{anyhow, Context};
    use tokio::io::AsyncWriteExt;
    let url = &secure(url);
    let mut req = http.get(url).header("Referer", referer);
    if let Some(c) = cookie {
        req = req.header("Cookie", c);
    }
    let mut r = tokio::time::timeout(std::time::Duration::from_secs(60), req.send()).await.context("timeout")??;
    if !r.status().is_success() {
        return Err(anyhow!("HTTP {}", r.status()));
    }
    if r.content_length().is_some_and(|n| n > MAX_BYTES) {
        return Err(anyhow!("too large: {:?}", r.content_length()));
    }
    let get = async {
        // 开头一小段够认出是什么；认不出（CDN 给了 200 的错误页、HTML）算没下成，不存成 .jpg，后面的也不下了
        let mut head: Vec<u8> = vec![];
        while head.len() < HEAD {
            let Some(c) = r.chunk().await? else { break };
            head.extend_from_slice(&c);
        }
        if head.is_empty() {
            return Err(anyhow!("empty"));
        }
        let ext = ext_of(&head).ok_or_else(|| anyhow!("not an image/video: {:?}", String::from_utf8_lossy(&head[..head.len().min(40)])))?;
        let part = dir.join(format!("{stem}.{ext}.part"));
        let guard = crate::tasks::Partial::new(&part);
        let mut f = tokio::io::BufWriter::with_capacity(256 << 10, tokio::fs::File::create(&part).await?);
        let mut n = head.len() as u64;
        f.write_all(&head).await?;
        while let Some(c) = r.chunk().await? {
            n += c.len() as u64;
            if n > MAX_BYTES {
                return Err(anyhow!("too large: over {MAX_BYTES}"));
            }
            f.write_all(&c).await?;
        }
        f.flush().await?;
        drop(f);
        let path = dir.join(format!("{stem}.{ext}"));
        tokio::fs::rename(&part, &path).await?;
        guard.keep();
        Ok((path, n))
    };
    tokio::time::timeout(std::time::Duration::from_secs(180), get).await.context("timeout")?
}

/// 一张图、一段实况视频最大多大（图一般几 MB，实况视频几 MB 到十几 MB）。边下边写盘，到了就停，不看对方报的大小
/// （2026-12-08 安全扫描 F27：原来先整个读进内存再看多大，不报大小的回应能一直读下去）
const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// 认是什么图要看的开头（HEIC / AVIF 的兼容品牌在 ftyp 盒子里，几十字节）
const HEAD: usize = 512;

/// 小红书给的图床、视频地址是 http 的：都支持 https（2026-12 试过 sns-video-*、sns-webpic-*、sns-img-*），换成 https 再下，
/// 路上的人换不了图。别的网站给的地址不动（不知道它有没有 https；抖音给的本来就是）
fn secure(url: &str) -> String {
    let Ok(mut u) = url::Url::parse(url) else { return url.to_string() };
    if u.scheme() == "http" && u.port().is_none() && u.domain().is_some_and(|d| d.ends_with(".xhscdn.com")) && u.set_scheme("https").is_ok() {
        return u.to_string();
    }
    url.to_string()
}

/// 实况的视频：MP4 / MOV（第 4 个字节起是 ftyp）才要，叫 mp4
fn video_ext(b: &[u8]) -> Option<&'static str> {
    (b.get(4..8) == Some(b"ftyp")).then_some("mp4")
}

/// 下图要用的：联网、登录状态（cookie）、ffmpeg（配实况）
pub struct Env {
    pub http: reqwest::Client,
    pub jar: crate::login::Jar,
    pub tools: crate::tools::Toolbox,
}

impl Env {
    pub fn of(ctx: &super::Ctx) -> Env {
        Env { http: ctx.http.clone(), jar: ctx.auth.jar(), tools: ctx.tools.clone() }
    }
}

/// 一张：原图（HEIC、下不了时用备用地址），实况的小视频配成实况照片（live_photo.rs）。每样最多试 TRIES 次
async fn one(ctx: &Env, g: &Gallery, k: usize, dir: &std::path::Path) -> (Option<Got>, u64) {
    let item = &g.items[k];
    let st = stem(k, g.items.len());
    let cookie = |u: &str| ctx.jar.header_for(u);
    let mut bytes = 0u64;
    let image = match existing(dir, &st) {
        Some(p) => Some(p),
        None => {
            let mut got = None;
            // 原图是 HEIC、有 JPEG 备用时先用 JPEG（Windows、剪辑软件都认）；JPEG 怎么都下不了就留着 HEIC
            let mut heic: Option<(std::path::PathBuf, u64)> = None;
            'tries: for t in 0..TRIES {
                for u in std::iter::once(&item.url).chain(item.alt.iter()) {
                    if heic.is_some() && u == &item.url {
                        continue;
                    }
                    match fetch(&ctx.http, u, &g.referer, cookie(u), dir, &st, image_ext).await {
                        Ok((p, b)) if p.extension().is_some_and(|e| e == "heic") && item.alt.is_some() && u == &item.url => {
                            heic = Some((p, b));
                        }
                        Ok((p, b)) => {
                            if let Some((h, _)) = heic.take() {
                                let _ = tokio::fs::remove_file(&h).await;
                            }
                            bytes += b;
                            got = Some(p);
                            break 'tries;
                        }
                        Err(e) => tracing::info!("图集第 {} 张（第 {} 次）没下成：{u}：{e:#}", k + 1, t + 1),
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(600 * (t as u64 + 1))).await;
            }
            match (got, heic) {
                (Some(p), _) => Some(p),
                (None, Some((h, b))) => {
                    bytes += b;
                    Some(h)
                }
                (None, None) => None,
            }
        }
    };
    let Some(image) = image else { return (None, bytes) };
    let Some(live_url) = &item.live else { return (Some(Got { image, live: None }), bytes) };
    // 实况：已经配好的（重试时）不再下
    let mov = dir.join(format!("{st}.mov"));
    let mp4 = dir.join(format!("{st}.mp4"));
    if std::fs::metadata(&mov).is_ok_and(|m| m.len() > 0) {
        return (Some(Got { image, live: Some(mov) }), bytes);
    }
    if std::fs::metadata(&mp4).is_ok_and(|m| m.len() > 0) {
        return (Some(Got { image, live: Some(mp4) }), bytes);
    }
    let tmp_stem = format!("{st}.live");
    let mut video = None;
    for t in 0..TRIES {
        match fetch(&ctx.http, live_url, &g.referer, cookie(live_url), dir, &tmp_stem, video_ext).await {
            Ok((p, b)) => {
                bytes += b;
                video = Some(p);
                break;
            }
            Err(e) => tracing::info!("图集第 {} 张的实况视频（第 {} 次）没下成：{e:#}", k + 1, t + 1),
        }
        tokio::time::sleep(std::time::Duration::from_millis(600 * (t as u64 + 1))).await;
    }
    let Some(video) = video else {
        // 视频没下成：图照样算下好了，只是不是实况
        return (Some(Got { image, live: None }), bytes);
    };
    // JPEG 才能写配对编号；别的格式就把视频照原样留着（不配对）
    let live = if image.extension().is_some_and(|e| e == "jpg") {
        match crate::live_photo::pair(&ctx.tools, &image, &video, &mov).await {
            Ok(_) => {
                let _ = tokio::fs::remove_file(&video).await;
                Some(mov)
            }
            Err(e) => {
                tracing::warn!("实况照片没配成对，照原样留着视频：{e:#}");
                tokio::fs::rename(&video, &mp4).await.ok().map(|_| mp4)
            }
        }
    } else {
        tokio::fs::rename(&video, &mp4).await.ok().map(|_| mp4)
    };
    (Some(Got { image, live }), bytes)
}

/// 下整个图集到 `dir`：一次 PARALLEL 张，每下好一张回调一次（第几张好了、一共下了多少字节）。
/// 返回每张的结果（没下成的是 None）。已经有的（上次下好的）直接算好了
pub async fn download(ctx: &Env, g: &Gallery, dir: &std::path::Path, mut on: impl FnMut(usize, bool, u64)) -> Vec<Option<Got>> {
    use futures_util::stream::{self, StreamExt};
    let mut out: Vec<Option<Got>> = vec![None; g.items.len()];
    let mut total = 0u64;
    let mut s = stream::iter(0..g.items.len()).map(|k| async move { (k, one(ctx, g, k, dir).await) }).buffer_unordered(PARALLEL);
    while let Some((k, (got, b))) = s.next().await {
        total += b;
        let ok = got.is_some();
        out[k] = got;
        on(k, ok, total);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_types() {
        assert_eq!(stem(0, 9), "01");
        assert_eq!(stem(9, 12), "10");
        assert_eq!(stem(4, 120), "005");
        assert_eq!(image_ext(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_ext(b"\x89PNG\r\n"), Some("png"));
        assert_eq!(image_ext(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(image_ext(b"\0\0\0\x18ftypheic\0\0"), Some("heic"));
        assert_eq!(image_ext(b"\0\0\0\x18ftypmif1\0\0"), Some("heic"));
        // AVIF 也用 mif1 当主品牌：兼容品牌里有 avif 就是 AVIF
        assert_eq!(image_ext(b"\0\0\0\x1cftypmif1\0\0\0\0mif1avifmiaf"), Some("avif"));
        assert_eq!(image_ext(b"\0\0\0\x1cftypmif1\0\0\0\0mif1heicmiaf"), Some("heic"));
        assert_eq!(image_ext(b"<html>"), None);
    }

    #[test]
    fn plain_http_is_upgraded() {
        assert_eq!(secure("http://sns-video-bd.xhscdn.com/stream/live.mp4?sign=a%2Fb"), "https://sns-video-bd.xhscdn.com/stream/live.mp4?sign=a%2Fb");
        for same in ["https://a.example/1.jpg", "http://127.0.0.1:8080/1.jpg", "http://a.example/1.jpg", "http://sns-img-qc.xhscdn.com:8080/1.jpg", "http://xhscdn.com.evil.example/1.jpg"] {
            assert_eq!(secure(same), same);
        }
    }

    /// 安全扫描 F27：不报大小、一直发的回应到上限就停，写了一半的不留；认不出的看完开头就不要了
    #[tokio::test]
    async fn endless_body_is_cut_off() {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::sync::Arc;
        let sent = Arc::new(AtomicU64::new(0));
        let s2 = sent.clone();
        let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
            let s = s2.clone();
            async move {
                let first: &[u8] = if uri.path() == "/a.jpg" { &[0xFF, 0xD8, 0xFF, 0xE0] } else { b"<html>" };
                let head = axum::body::Bytes::from([first, &[0u8; 1024]].concat());
                let more = axum::body::Bytes::from(vec![0u8; 1 << 20]);
                axum::body::Body::from_stream(futures_util::stream::unfold(Some(head), move |h| {
                    let (s, more) = (s.clone(), more.clone());
                    async move {
                        let b = h.unwrap_or(more);
                        s.fetch_add(b.len() as u64, Ordering::SeqCst);
                        Some((Ok::<_, std::io::Error>(b), None))
                    }
                }))
            }
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await });
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let d = tempfile::tempdir().unwrap();
        let e = fetch(&http, &format!("http://{addr}/b.jpg"), "", None, d.path(), "02", image_ext).await.unwrap_err();
        assert!(e.to_string().contains("not an image"), "{e:#}");
        assert!(sent.load(Ordering::SeqCst) < 50 << 20, "认不出就不接着下");
        let e = fetch(&http, &format!("http://{addr}/a.jpg"), "", None, d.path(), "01", image_ext).await.unwrap_err();
        assert!(e.to_string().contains("too large"), "{e:#}");
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 0, "写了一半的不留");
    }

    #[test]
    fn existing_files_count_as_done() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("01.jpg"), b"x").unwrap();
        std::fs::write(d.path().join("02.jpg.part"), b"x").unwrap();
        std::fs::write(d.path().join("03.png"), b"").unwrap();
        assert!(existing(d.path(), "01").is_some());
        assert!(existing(d.path(), "02").is_none());
        assert!(existing(d.path(), "03").is_none());
    }

    /// 本机起一个小服务：/1.jpg 正常，/2.heic 是 HEIC（有 JPEG 备用），/3 前两次 500 第三次才给，/4 一直 404，/live.mp4 是实况视频
    #[tokio::test]
    async fn download_a_gallery() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let ff = |args: &[&str], out: &std::path::Path| assert!(std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out).status().unwrap().success());
        ff(&["-f", "lavfi", "-i", "color=c=red:s=64x64", "-frames:v", "1"], &src.join("a.jpg"));
        ff(&["-f", "lavfi", "-i", "testsrc2=size=64x64:rate=10:duration=1", "-pix_fmt", "yuv420p"], &src.join("live.mp4"));
        let jpg = std::fs::read(src.join("a.jpg")).unwrap();
        let mp4 = std::fs::read(src.join("live.mp4")).unwrap();
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0heicmif1".to_vec();
        let hits = Arc::new(AtomicUsize::new(0));
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let h2 = hits.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let (code, body): (&str, Vec<u8>) = match path.as_str() {
                    "/1.jpg" | "/2.jpg" => ("200 OK", jpg.clone()),
                    "/2.heic" => ("200 OK", heic.clone()),
                    "/3" => {
                        if h2.fetch_add(1, Ordering::SeqCst) < 2 {
                            ("500 Oops", vec![])
                        } else {
                            ("200 OK", jpg.clone())
                        }
                    }
                    "/live.mp4" => ("200 OK", mp4.clone()),
                    _ => ("404 Not Found", vec![]),
                };
                let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        let u = |p: &str| format!("http://127.0.0.1:{port}{p}");
        let g = Gallery {
            title: "t".into(),
            author: None,
            page: u("/post"),
            site: "小红书".into(),
            referer: u("/"),
            items: vec![
                Item { url: u("/1.jpg"), alt: None, live: Some(u("/live.mp4")) },
                Item { url: u("/2.heic"), alt: Some(u("/2.jpg")), live: None },
                Item { url: u("/3"), alt: None, live: None },
                Item { url: u("/4"), alt: None, live: None },
            ],
        };
        let env = Env { http: reqwest::Client::new(), jar: crate::login::Auth::default().jar(), tools: crate::tools::Toolbox::default() };
        let out = d.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let mut calls = 0;
        let r = download(&env, &g, &out, |_, _, _| calls += 1).await;
        assert_eq!(calls, 4);
        // 1：图 + 配好对的 .mov；2：HEIC 换成了 JPEG；3：第三次才给，照样下到；4：没下成
        assert_eq!(r[0].as_ref().unwrap().image, out.join("01.jpg"));
        assert_eq!(r[0].as_ref().unwrap().live.as_deref(), Some(out.join("01.mov").as_path()));
        assert_eq!(r[1].as_ref().unwrap().image, out.join("02.jpg"));
        assert!(!out.join("02.heic").exists());
        assert_eq!(r[2].as_ref().unwrap().image, out.join("03.jpg"));
        assert!(r[3].is_none());
        // 没有留下 .part、中间视频
        let names: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".part") && !n.contains(".live.")), "{names:?}");
        // 重试：下好的不再下（/3 已经不会再出错，计数不再增加）
        let before = hits.load(Ordering::SeqCst);
        let r2 = download(&env, &g, &out, |_, _, _| {}).await;
        assert_eq!(hits.load(Ordering::SeqCst), before);
        assert!(r2[0].is_some() && r2[3].is_none());
    }
}
