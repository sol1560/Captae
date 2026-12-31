//! 下好的文件里写进标题、作者、日期、封面和章节（docs/DESIGN.md 4.14）。拿到别的播放器、媒体库、手机里也认得出是什么。
//!
//! 不用 yt-dlp 的 `--embed-metadata` / `--embed-thumbnail`，下完以后自己用 ffmpeg 写：
//! - M3U8、视频号不经过 yt-dlp，也要写；
//! - yt-dlp 封面写不进去时整个下载算失败，这里写不进去只记一句，原来的文件照样能用；
//! - 只下一段、下完再剪掉几段的，章节的时间要跟着挪。
//!
//! 画面和声音一律照搬（`-c copy`），先写到旁边的文件，核对过再换上去。

use crate::engine::{Chapter, Ctx};
use crate::ffmpeg::{Job, Probe};
use crate::model::Section;
use crate::tools::{Tool, Toolbox};
use crate::{tr, util};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 封面最多下多大
const COVER_BYTES: usize = 20 * 1024 * 1024;

/// 要写进文件的
#[derive(Debug, Clone, Default)]
pub struct Info {
    pub title: String,
    pub artist: String,
    /// `2026-12-30`
    pub date: String,
    /// 封面（JPEG）
    pub cover: Option<PathBuf>,
    pub chapters: Vec<Chapter>,
}

impl Info {
    fn is_empty(&self) -> bool {
        self.title.is_empty() && self.artist.is_empty() && self.date.is_empty() && self.cover.is_none() && self.chapters.is_empty()
    }
}

/// 封面怎么放进这种封装
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cover {
    /// 当成一路「附带的图片」（MP4、M4A、MP3、FLAC）
    Picture,
    /// 附件（MKV）
    Attachment,
    /// 放不了（WebM、WAV、Opus）
    No,
}

/// 这种扩展名写不写、封面怎么放。别的（TS、FLV、AVI、图片……）不写
fn cover_of(ext: &str) -> Option<Cover> {
    Some(match ext {
        "mp4" | "m4v" | "mov" | "m4a" | "mp3" | "flac" => Cover::Picture,
        "mkv" => Cover::Attachment,
        "webm" | "opus" | "ogg" | "wav" => Cover::No,
        _ => return None,
    })
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// 只下一段时的章节：挪到这一段自己的时间上，不在这一段里的去掉
pub fn chapters_in(list: &[Chapter], sec: Option<&Section>) -> Vec<Chapter> {
    let (from, to) = sec.map_or((0.0, f64::MAX), |s| (s.start, s.end.unwrap_or(f64::MAX)));
    list.iter()
        .filter_map(|c| {
            let (start, end) = (c.start.max(from) - from, c.end.min(to) - from);
            // 差不到十分之一秒的是接缝，不算一章
            (end - start >= 0.1).then(|| Chapter { start, end, title: c.title.clone() })
        })
        .collect()
}

/// 去掉了赞助片段以后的章节：开始和结束都挪到剪完的时间上，整章都被剪掉的不要
pub fn chapters_cut(list: Vec<Chapter>, cuts: Option<&crate::sponsor::Cuts>) -> Vec<Chapter> {
    let Some(c) = cuts.filter(|c| c.count() > 0) else { return list };
    list.into_iter()
        .filter_map(|x| {
            // 按原视频的时间算还剩多少：剪出来的每段会多带几帧，按剪完的时间算，整章剪掉的也会剩下零点几秒
            let left: f64 = c.keep.iter().map(|(a, b)| (b.min(x.end) - a.max(x.start)).max(0.0)).sum();
            let (start, end) = (c.at(x.start), c.at(x.end));
            (left >= 0.1 && end > start).then_some(Chapter { start, end, title: x.title })
        })
        .collect()
}

/// ffmpeg 的 ffmetadata 文件，只放章节。`=`、`;`、`#`、`\` 和换行要转义
fn chapters_file(list: &[Chapter]) -> String {
    let esc = |s: &str| {
        s.chars().fold(String::new(), |mut o, c| {
            match c {
                '=' | ';' | '#' | '\\' => o.extend(['\\', c]),
                '\n' | '\r' => o.push(' '),
                c => o.push(c),
            }
            o
        })
    };
    let ms = |t: f64| (t * 1000.0).round() as u64;
    list.iter().fold(String::from(";FFMETADATA1\n"), |o, c| o + &format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n", ms(c.start), ms(c.end), esc(&c.title)))
}

/// ffmpeg 的参数：（输入，其余）。`chapters`：章节文件；`has_cover`：文件自己已经带着封面；`videos`：有几路真正的画面
fn args(src: &Path, ext: &str, i: &Info, chapters: Option<&Path>, has_cover: bool, videos: usize) -> (Vec<String>, Vec<String>) {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let how = cover_of(ext).unwrap_or(Cover::No);
    // 文件自己带着封面的（播客的 MP3 常这样）留着它的
    let cover = i.cover.as_ref().filter(|_| !has_cover);
    let mut pre = vec!["-i".into(), src.display().to_string()];
    let mut n = 1;
    let mut mid = vec![];
    // 0:V 是真正的画面，0:v 连封面也算
    mid.extend(s(&["-map", if has_cover && how == Cover::Picture { "0:v?" } else { "0:V?" }, "-map", "0:a?", "-map", "0:s?"]));
    let mut from = "0".to_string();
    if let Some(c) = chapters {
        pre.extend(s(&["-f", "ffmetadata", "-i"]));
        pre.push(c.display().to_string());
        from = n.to_string();
        n += 1;
    }
    if let (Some(c), Cover::Picture) = (cover, how) {
        pre.extend(["-i".into(), c.display().to_string()]);
        mid.extend(["-map".into(), format!("{n}:v:0")]);
    }
    mid.extend(s(&["-c", "copy", "-map_metadata", "0", "-map_chapters"]));
    mid.push(from);
    for (k, v) in [("title", &i.title), ("artist", &i.artist), ("date", &i.date)] {
        if !v.is_empty() {
            mid.extend(["-metadata".into(), format!("{k}={v}")]);
            // Opus、Ogg 的标签写在声音那一路上
            if matches!(ext, "opus" | "ogg") {
                mid.extend(["-metadata:s:a:0".into(), format!("{k}={v}")]);
            }
        }
    }
    match (cover, how) {
        (Some(_), Cover::Picture) => mid.extend([format!("-disposition:v:{videos}"), "attached_pic".into()]),
        (Some(c), Cover::Attachment) => {
            mid.extend(["-attach".into(), c.display().to_string()]);
            mid.extend(s(&["-metadata:s:t", "mimetype=image/jpeg", "-metadata:s:t", "filename=cover.jpg"]));
        }
        _ => {}
    }
    match ext {
        // -strict unofficial：不加的话杜比视界、全景视频的标记会丢
        "mp4" | "m4v" | "mov" | "m4a" => mid.extend(s(&["-strict", "unofficial", "-movflags", "+faststart"])),
        // Windows 的资源管理器只认 ID3v2.3
        "mp3" => mid.extend(s(&["-id3v2_version", "3"])),
        _ => {}
    }
    (pre, mid)
}

/// 文件里有几路真正的画面、自己带没带封面
async fn pictures(tools: &Toolbox, p: &Path) -> Result<(usize, bool)> {
    let mut c = tools.command(Tool::Ffprobe)?;
    c.args(["-v", "error", "-select_streams", "v", "-show_entries", "stream_disposition=attached_pic", "-of", "default=nw=1:nk=1"]).arg(p);
    let o = crate::tools::run_ok(c).await?;
    let all: Vec<bool> = String::from_utf8_lossy(&o).lines().map(|l| l.trim() == "1").collect();
    Ok((all.iter().filter(|x| !**x).count(), all.contains(&true)))
}

/// 写好的和原来的是不是同一份：画面、声音都在，时长没变
fn same(a: &Probe, b: &Probe) -> bool {
    let near = match (a.duration, b.duration) {
        (Some(x), Some(y)) => (x - y).abs() <= 1.0 + x * 0.01,
        (None, _) => true,
        _ => false,
    };
    near && a.vcodec == b.vcodec && a.acodec == b.acodec && (a.width, a.height) == (b.width, b.height)
}

/// 把 `i` 写进 `path`。没写成时原来的文件一个字节都不动。这种封装写不了、没有要写的：什么都不做，回 false
pub async fn write(tools: &Toolbox, path: &Path, i: &Info, on: impl FnMut(f64)) -> Result<bool> {
    let ext = ext_of(path);
    if cover_of(&ext).is_none() || i.is_empty() {
        return Ok(false);
    }
    let before = crate::ffmpeg::probe(tools, path).await?;
    if before.kind == "image" {
        return Ok(false);
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let stamp = util::stamp();
    // 只有一章的等于没有
    let list = (i.chapters.len() > 1).then(|| dir.join(format!(".captae-tag-{stamp}.txt")));
    let _list = list.as_ref().map(crate::tasks::Partial::new);
    if let Some(p) = &list {
        // 章节比画面长时（网站写的整秒数），MP4 会跟着变长
        let end = before.duration.unwrap_or(f64::MAX);
        let sec = Section { start: 0.0, end: Some(end), precise: false };
        tokio::fs::write(p, chapters_file(&chapters_in(&i.chapters, Some(&sec)))).await?;
    }
    let (videos, has_cover) = pictures(tools, path).await?;
    // MKV 自己带的封面照搬不过去（会变成一路普通的画面）：不动它
    if has_cover && ext == "mkv" {
        return Ok(false);
    }
    let (pre, mid) = args(path, &ext, i, list.as_deref(), has_cover, videos);
    let tmp = dir.join(format!(".captae-tag-{stamp}.{ext}"));
    Job { tools, duration: before.duration, extra: vec![] }.run(&pre, &mid, &tmp, on).await?;
    let done = crate::tasks::Partial::new(&tmp);
    let after = crate::ffmpeg::probe(tools, &tmp).await?;
    if !same(&before, &after) {
        bail!("tagged file differs: {before:?} / {after:?}");
    }
    crate::engine::ytdlp::put(&tmp, path).await?;
    done.keep();
    Ok(true)
}

/// 下封面，做成 JPEG（长边最多 1280）。下不到、读不了就没有封面，不算错
async fn fetch_cover(ctx: &Ctx, url: &str, page: &str, out: &Path) -> Result<()> {
    use futures_util::StreamExt;
    let mut req = ctx.http.get(url).header("User-Agent", crate::net::UA).timeout(Duration::from_secs(20));
    if page.starts_with("http") {
        req = req.header("Referer", page);
    }
    let r = req.send().await?.error_for_status()?;
    let mut body = r.bytes_stream();
    let mut b = vec![];
    while let Some(c) = body.next().await {
        b.extend_from_slice(&c?);
        if b.len() > COVER_BYTES {
            bail!("cover is larger than {COVER_BYTES} bytes");
        }
    }
    let raw = out.with_extension("src");
    let _raw = crate::tasks::Partial::new(&raw);
    tokio::fs::write(&raw, b).await?;
    let mut c = ctx.tools.command(Tool::Ffmpeg)?;
    c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(&raw);
    c.args(["-frames:v", "1", "-vf", "scale='if(gte(iw,ih),min(1280,iw),-2)':'if(gte(iw,ih),-2,min(1280,ih))'", "-pix_fmt", "yuvj420p", "-q:v", "3", "-f", "image2", "-c:v", "mjpeg"]).arg(out);
    crate::tools::run_ok(c).await.context("cover to jpeg")?;
    // 有的网站没有封面时给一张 1×1 的透明图（B 站的老视频）
    let p = crate::ffmpeg::probe(&ctx.tools, out).await?;
    if p.width.zip(p.height).is_none_or(|(w, h)| w.min(h) < 32) {
        bail!("cover is only {:?}x{:?}", p.width, p.height);
    }
    Ok(())
}

/// 下载完的最后一步：设置里开着就写。写不进去不算下载失败，任务记录里说一句
pub async fn apply(ctx: &Ctx, path: &Path, title: Option<&str>, cuts: Option<&crate::sponsor::Cuts>) {
    let snap = ctx.h.snapshot();
    // 高级参数里自己写了 --embed-* 的照他的
    let by_hand = snap.req.raw_args.iter().flatten().any(|a| a.starts_with("--embed-") || a.starts_with("--no-embed-") || a == "--add-metadata");
    // 手机上没有 ffmpeg
    if !ctx.settings.embed_info || by_hand || cover_of(&ext_of(path)).is_none() || !ctx.tools.has(Tool::Ffmpeg) || !ctx.tools.has(Tool::Ffprobe) {
        return;
    }
    let meta = snap.meta.clone().unwrap_or_default();
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut info = Info {
        title: one_line(title.or(meta.title.as_deref()).unwrap_or("")),
        artist: one_line(meta.uploader.as_deref().unwrap_or("")),
        date: meta.date.clone().unwrap_or_default(),
        cover: None,
        chapters: chapters_cut(chapters_in(&meta.chapters, snap.section.as_ref()), cuts),
    };
    let jpg = path.with_file_name(format!(".captae-tag-{}.jpg", util::stamp()));
    let _jpg = crate::tasks::Partial::new(&jpg);
    if let (Some(u), Some(Cover::Picture | Cover::Attachment)) = (meta.thumbnail.as_deref().filter(|u| u.starts_with("http")), cover_of(&ext_of(path))) {
        match fetch_cover(ctx, u, meta.webpage_url.as_deref().unwrap_or(&snap.url), &jpg).await {
            Ok(()) => info.cover = Some(jpg.clone()),
            Err(e) => tracing::info!("封面没拿到，不写进文件：{e:#}"),
        }
    }
    if info.is_empty() {
        return;
    }
    ctx.h.update(|j| {
        j.phase = crate::model::Phase::Post;
        j.merge = 0.0;
        j.speed = 0.0;
        j.log(tr!("正在把标题、封面这些写进文件"));
    });
    let h = ctx.h.clone();
    let r = write(&ctx.tools, path, &info, move |p| {
        h.update(|j| j.merge = p * 100.0);
    })
    .await;
    if let Err(e) = r {
        tracing::warn!("标题、封面没写进 {}：{e:#}", path.display());
        ctx.h.update(|j| j.warn(tr!("标题、封面没能写进文件，视频本身没有影响")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;
    use crate::music::media::tests::make;

    fn ch(start: f64, end: f64, title: &str) -> Chapter {
        Chapter { start, end, title: title.into() }
    }

    #[test]
    fn chapters_follow_the_section() {
        let all = [ch(0.0, 10.0, "一"), ch(10.0, 20.0, "二"), ch(20.0, 30.0, "三")];
        let sec = |start, end| Section { start, end, precise: false };
        assert_eq!(chapters_in(&all, None), all);
        assert_eq!(chapters_in(&all, Some(&sec(5.0, Some(20.0)))), [ch(0.0, 5.0, "一"), ch(5.0, 15.0, "二")]);
        assert_eq!(chapters_in(&all, Some(&sec(25.0, None))), [ch(0.0, 5.0, "三")]);
        // 去掉了赞助片段：按剪完以后的时间，整章被剪掉的不要；结尾落在剪掉那段里的算到接缝
        let cuts = crate::sponsor::Cuts { dur: 30.0, keep: vec![(0.0, 8.0), (20.0, 30.0)], starts: vec![0.0, 8.2], kinds: vec!["sponsor".into()] };
        assert_eq!(chapters_cut(all.to_vec(), Some(&cuts)), [ch(0.0, 8.2, "一"), ch(8.2, 18.2, "三")]);
        assert_eq!(chapters_cut(all.to_vec(), None), all);
        assert_eq!(chapters_file(&[ch(0.0, 1.5, "a=b;c#d\\e\nf")]), ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=1500\ntitle=a\\=b\\;c\\#d\\\\e f\n");
    }

    struct Seen {
        tags: String,
        chapters: Vec<(String, f64)>,
        /// 最后一章到哪为止
        last: f64,
        /// 每一路：种类、是不是封面
        streams: Vec<(String, bool)>,
    }

    fn look(p: &Path) -> Seen {
        let o = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags:stream_tags:stream=codec_type:stream_disposition=attached_pic:chapter", "-show_chapters", "-of", "json"]).arg(p).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Seen {
            tags: format!("{}{}", v["format"]["tags"], list("streams").iter().map(|s| s["tags"].to_string()).collect::<String>()),
            chapters: list("chapters").iter().map(|c| (c["tags"]["title"].as_str().unwrap_or("").to_string(), c["start_time"].as_str().unwrap().parse().unwrap())).collect(),
            last: list("chapters").last().map_or(0.0, |c| c["end_time"].as_str().unwrap().parse().unwrap()),
            streams: list("streams").iter().map(|s| (s["codec_type"].as_str().unwrap_or("").to_string(), s["disposition"]["attached_pic"] == 1)).collect(),
        }
    }

    impl Seen {
        fn covers(&self) -> usize {
            self.streams.iter().filter(|s| s.1).count()
        }
        fn pictures(&self) -> usize {
            self.streams.iter().filter(|s| s.0 == "video" && !s.1).count()
        }
    }

    const AV: &[&str] = &["-f", "lavfi", "-i", "testsrc2=d=6:size=320x180:r=25", "-f", "lavfi", "-i", "sine=d=6"];

    fn info(dir: &Path) -> Info {
        let cover = dir.join("c.jpg");
        assert!(make(&["-f", "lavfi", "-i", "testsrc=size=640x360", "-frames:v", "1"], &cover));
        Info { title: "标题 = \"引号\"; 测试".into(), artist: "某某".into(), date: "2026-12-30".into(), cover: Some(cover), chapters: vec![ch(0.0, 2.0, "开头"), ch(2.0, 60.0, "正片 #1")] }
    }

    #[tokio::test]
    async fn writes_every_container() {
        let d = tempfile::tempdir().unwrap();
        let tools = Toolbox::default();
        if !make(&["-f", "lavfi", "-i", "sine=d=1"], &d.path().join("x.wav")) {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let i = info(d.path());
        // （文件名，怎么做，有没有封面，有没有章节）
        let h264 = ["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"];
        let sine = ["-f", "lavfi", "-i", "sine=d=6"];
        let cases: Vec<(&str, Vec<&str>, bool, bool)> = vec![
            ("a.mp4", [AV, &h264].concat(), true, true),
            ("b.mkv", [AV, &h264].concat(), true, true),
            ("c.webm", [AV, &["-c:v", "libvpx", "-c:a", "libopus"]].concat(), false, true),
            ("d.m4a", [&sine[..], &["-c:a", "aac"]].concat(), true, true),
            ("e.mp3", [&sine[..], &["-c:a", "libmp3lame"]].concat(), true, true),
            ("f.flac", sine.to_vec(), true, false),
            ("g.wav", sine.to_vec(), false, false),
            ("h.opus", [&sine[..], &["-c:a", "libopus"]].concat(), false, true),
        ];
        for (name, how, cover, chapters) in cases {
            let p = d.path().join(name);
            if !make(&how, &p) {
                eprintln!("skip: 这份 ffmpeg 做不了 {name}");
                continue;
            }
            let before = ffmpeg::probe(&tools, &p).await.unwrap();
            assert!(write(&tools, &p, &i, |_| {}).await.unwrap(), "{name}");
            let after = ffmpeg::probe(&tools, &p).await.unwrap();
            assert_eq!((&after.kind, &after.vcodec, &after.acodec), (&before.kind, &before.vcodec, &before.acodec), "{name}");
            assert!((after.duration.unwrap() - before.duration.unwrap()).abs() < 0.2, "{name}: {:?} → {:?}", before.duration, after.duration);
            let s = look(&p);
            assert!(s.tags.contains("标题 = ") && s.tags.contains("测试"), "{name}: {}", s.tags);
            assert_eq!(s.covers(), cover as usize, "{name}: {:?}", s.streams);
            assert_eq!(s.pictures(), before.vcodec.is_some() as usize, "{name}: {:?}", s.streams);
            if chapters {
                assert_eq!(s.chapters.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["开头", "正片 #1"], "{name}");
                assert!((s.chapters[1].1 - 2.0).abs() < 0.05, "{name}");
            }
            // 再写一次：不会多出一张封面
            if name != "b.mkv" {
                assert!(write(&tools, &p, &i, |_| {}).await.unwrap(), "{name}");
                assert_eq!(look(&p).covers(), cover as usize, "{name} 第二次");
            }
        }
        // 不留临时文件；写不了的封装、没有要写的：不动
        assert!(std::fs::read_dir(d.path()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
        let ts = d.path().join("t.ts");
        assert!(make(&[AV, &h264].concat(), &ts));
        let was = std::fs::read(&ts).unwrap();
        assert!(!write(&tools, &ts, &i, |_| {}).await.unwrap() && !write(&tools, &d.path().join("a.mp4"), &Info::default(), |_| {}).await.unwrap());
        assert_eq!(std::fs::read(&ts).unwrap(), was);
        // 不是媒体：报错，原来的文件不动
        let bad = d.path().join("bad.mp4");
        std::fs::write(&bad, b"not a video").unwrap();
        assert!(write(&tools, &bad, &i, |_| {}).await.is_err());
        assert_eq!(std::fs::read(&bad).unwrap(), b"not a video");
    }

    /// 带了封面以后，剪辑、拼接、转换、转音频照常：声音文件剪得动（原来 ffmpeg 会卡住），不多出一路画面
    #[tokio::test]
    async fn tagged_files_still_edit() {
        let d = tempfile::tempdir().unwrap();
        let tools = Toolbox::default();
        let (v, k, a) = (d.path().join("v.mp4"), d.path().join("k.mkv"), d.path().join("a.m4a"));
        let h264 = ["-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "aac"];
        if !make(&[AV, &h264].concat(), &v) {
            return eprintln!("skip: 没有 ffmpeg");
        }
        assert!(make(&[AV, &h264].concat(), &k) && make(&["-f", "lavfi", "-i", "sine=d=6", "-c:a", "aac"], &a));
        let i = info(d.path());
        for p in [&v, &k, &a] {
            assert!(write(&tools, p, &i, |_| {}).await.unwrap());
        }
        const LIMIT: Duration = Duration::from_secs(60);
        let cut = ffmpeg::TrimOpts { start: 1.0, end: 4.0, ..Default::default() };
        for p in [&v, &k, &a] {
            let o = tokio::time::timeout(LIMIT, ffmpeg::trim(&tools, p, &cut, None, vec![], |_| {})).await.expect("卡住了").unwrap();
            let q = ffmpeg::probe(&tools, &o).await.unwrap();
            assert!((q.duration.unwrap() - 3.0).abs() < 1.3, "{p:?}: {:?}", q.duration);
            assert_eq!(look(&o).pictures(), (p != &a) as usize, "{p:?}");
            assert!(look(&o).last < 4.3, "{p:?}：章节没跟着剪短，到 {}", look(&o).last);
        }
        for p in [&v, &k] {
            let o = ffmpeg::concat(&tools, &[p.clone(), p.clone()], None, |_| {}).await.unwrap();
            let s = look(&o);
            assert_eq!((s.pictures(), s.streams.len()), (1, 2), "拼起来的只有画面和声音：{:?}", s.streams);
            assert!((ffmpeg::probe(&tools, &o).await.unwrap().duration.unwrap() - 12.0).abs() < 0.5);
        }
        for (p, to, want) in [(&v, "MKV", 1), (&v, "MOV", 1), (&k, "MP4", 1), (&v, "MP3", 0), (&a, "MP4", 0), (&a, "MP3", 0)] {
            let o = tokio::time::timeout(LIMIT, ffmpeg::convert(&tools, p, to, None, vec![], |_| {})).await.expect("卡住了").unwrap_or_else(|e| panic!("{p:?} → {to}：{e:#}"));
            assert_eq!(look(&o).pictures(), want, "{p:?} → {to}");
        }
    }
}
