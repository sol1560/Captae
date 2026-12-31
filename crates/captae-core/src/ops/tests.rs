//! `ops` 的测试：后台的几件事按给的间隔做、给手机看的样子里没有路径、几处搬过来以后结果和原来一样。
//! 各条命令本身（参数、返回值、权限）在 `crates/captae-api/src/tests.rs` 里对着 HTTP 接口逐条调。

use super::*;
use crate::library::NewAsset;
#[cfg(unix)]
use crate::model::Event;
use crate::{Options, Paths};
use serde_json::{json, Value};
use std::time::Duration;

async fn core(dir: &std::path::Path) -> Core {
    let paths = Paths::portable(dir);
    paths.ensure().unwrap();
    std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
}

fn add(core: &Core, kind: &str, title: &str, file: &str) -> i64 {
    let p = core.paths.movies.join(file);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"x").unwrap();
    core.lib.add(&NewAsset { kind: kind.into(), title: title.into(), path: p, format: "MP4".into(), size: 1, ..Default::default() }).unwrap()
}

/// 等一条满足条件的事件（最多 20 秒）。只有后台工作那一项用，那一项的假 yt-dlp 是 sh 脚本，只在 unix 跑
#[cfg(unix)]
async fn wait_event(rx: &mut tokio::sync::broadcast::Receiver<Event>, what: &str, f: impl Fn(&Event) -> bool) -> Event {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let e = rx.recv().await.expect("事件通道断了");
            if f(&e) {
                return e;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("20 秒内没等到：{what}"))
}

#[test]
fn timing_is_what_the_desktop_app_used() {
    // 1.0 之前写在桌面端 main.rs 和 subs_cmds.rs 里的数：20 秒后补归类、30 秒后补逐句字幕（最多 500 条）、订阅 60 秒后第一次查、之后每 10 分钟
    let t = background::Timing::default();
    assert_eq!((t.sweep_after, t.backfill_after, t.backfill_max, t.subs_after, t.subs_every), (Duration::from_secs(20), Duration::from_secs(30), 500, Duration::from_secs(60), Duration::from_secs(600)));
}

/// 后台的几件事：到点补逐句字幕（读进了就发素材库事件）、到点查到期的订阅（查完发 subs 事件、不再到期）、补归类跑过不出错；停得下来
#[cfg(unix)]
#[tokio::test]
async fn background_work_runs_on_its_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    // 假的 yt-dlp：读取（-J）回一个两条视频的播放列表（只有一条时会被当成单个视频）
    let list = r#"{"_type":"playlist","id":"PLbg","title":"后台测试","entries":[{"id":"bbbbbbbbbb1","title":"第一个","duration":3,"url":"https://www.youtube.com/watch?v=bbbbbbbbbb1","playlist_index":1},{"id":"bbbbbbbbbb2","title":"第二个","duration":3,"url":"https://www.youtube.com/watch?v=bbbbbbbbbb2","playlist_index":2}]}"#;
    let fake = dir.path().join("yt-dlp");
    crate::tools::testkit::write_script(&fake, &format!("#!/bin/sh\nfor a; do case \"$a\" in --version) echo 2026.01.01; exit 0;; --list-impersonate-targets) exit 0;; esac; done\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{list}'; exit 0; fi; done\nexit 1\n"));
    c.patch_settings(&json!({"ytdlpPath": fake})).unwrap();
    // 一个订阅，上次查是很久以前：到期了
    let v = subs::add(&c, "https://www.youtube.com/playlist?list=PLbg", None, None).await.unwrap();
    let sub = v["subs"][0]["id"].as_i64().unwrap();
    c.lib.with_db(|db| Ok(db.execute("UPDATE subs SET last_check = 0 WHERE id = ?1", [sub])?)).unwrap();
    assert_eq!(crate::subs::due(&c).unwrap(), [sub]);
    // 一条有文字稿、还没有逐句字幕的旧素材，旁边有 .zh.srt
    let id = add(&c, "video", "旧素材", "旧素材.mp4");
    c.lib.set_transcript(id, "大家好 今天讲怎么下载视频").unwrap();
    std::fs::write(c.paths.movies.join("旧素材.zh.srt"), "1\n00:00:00,000 --> 00:00:02,000\n大家好\n\n2\n00:00:02,000 --> 00:00:04,000\n今天讲怎么下载视频\n").unwrap();
    assert!(c.lib.cues(id, None).unwrap().1.is_empty());

    let mut rx = c.subscribe();
    let t = background::Timing { sweep_after: Duration::from_millis(30), backfill_after: Duration::from_millis(60), backfill_max: 500, subs_after: Duration::from_millis(90), subs_every: Duration::from_millis(200), live_after: Duration::from_secs(3600), live_every: Duration::from_secs(3600) };
    let bg = background::start_with(c.clone(), t);
    assert!(!bg.finished());
    wait_event(&mut rx, "补逐句字幕以后的素材库事件", |e| matches!(e, Event::Library)).await;
    let (lang, cues) = c.lib.cues(id, None).unwrap();
    assert_eq!((lang.as_str(), cues.len(), cues[1].text.as_str()), ("zh", 2, "今天讲怎么下载视频"));
    wait_event(&mut rx, "查完到期的订阅以后的 subs 事件", |e| matches!(e, Event::Subs { .. })).await;
    assert!(crate::subs::due(&c).unwrap().is_empty(), "查过了，6 小时内不再到期");
    assert_eq!(background::check_due_subs(&c).await, 0);
    // 循环接着转（没有到期的就什么都不做），直到停下来
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!bg.finished());
    bg.stop();
    for _ in 0..100 {
        if bg.finished() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("后台工作没有停下来");
}

/// 复刻的整站的定格版：不开 desktop 也能用的这一份，和 web.rs 里那一份结果一样
#[tokio::test]
async fn site_snapshot_reads_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    let site = c.paths.documents.join("example.com");
    std::fs::create_dir_all(site.join("snapshots")).unwrap();
    let id = c.lib.add(&NewAsset { kind: "site".into(), title: "example.com".into(), path: site.clone(), ..Default::default() }).unwrap();
    let both = |c: &Core| {
        let ours = library::site_snapshot(c, id).map_err(|e| e.to_string());
        #[cfg(feature = "desktop")]
        assert_eq!(ours, c.site_snapshot(id).map_err(|e| e.to_string()), "和 Core::site_snapshot 一样");
        ours
    };
    // 还没有清单：报错（两份报的是同一句）
    assert!(both(&c).unwrap_err().starts_with("read "));
    // 清单里的路径：往外走的不认、空的跳过、文件不在的跳过，取第一个真有的
    std::fs::write(site.join("captae-site.json"), r#"{"version":1,"start":"https://example.com/","title":"Ex \ud83d","pages":[{"url":"https://example.com/","snapshot":""},{"url":"https://example.com/a","snapshot":"../../../etc/passwd"},{"url":"https://example.com/b","snapshot":"snapshots/p03.html"},{"url":"https://example.com/c","snapshot":"snapshots/p04.html"}]}"#).unwrap();
    assert_eq!(both(&c).unwrap(), None);
    std::fs::write(site.join("snapshots/p04.html"), "<html></html>").unwrap();
    assert_eq!(both(&c).unwrap(), Some(site.join("snapshots/p04.html")));
    std::fs::write(site.join("snapshots/p03.html"), "<html></html>").unwrap();
    assert_eq!(both(&c).unwrap(), Some(site.join("snapshots/p03.html")));
    // 不是整站的素材
    let v = add(&c, "video", "视频", "a.mp4");
    assert!(library::site_snapshot(&c, v).is_err() && library::site_snapshot(&c, 9999).is_err());
}

#[tokio::test]
async fn phones_never_see_paths() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    let id = add(&c, "video", "一条素材", "a.mp4");
    let a = c.lib.get(id).unwrap().unwrap();
    assert!(serde_json::to_value(&a).unwrap().get("path").is_some());
    let v = lan::asset_json(&a);
    assert_eq!((v.get("path"), v.get("thumb"), v["hasThumb"].as_bool(), v["title"].as_str()), (None, None, Some(false), Some("一条素材")));
    // 封面：只说有没有
    let thumb = c.paths.thumbs.join("1.jpg");
    std::fs::write(&thumb, b"jpeg").unwrap();
    let mut with_thumb = json!({"id": 1, "path": "/Users/x/a.mp4", "thumb": thumb});
    lan::strip_asset(&mut with_thumb);
    assert_eq!(with_thumb, json!({"id": 1, "hasThumb": true}));
    // 任务：没有文件路径、录直播的中间目录、本机的封面；网上的封面留着
    let mut job = json!({"id": 3, "title": "t", "path": "/Users/x/Movies/t.mp4", "thumb": "/Users/x/Library/thumbs/3.jpg", "rec": {"since": 1, "raw": "/Users/x/rec", "out": "/Users/x/out", "secs": 9}});
    lan::strip_job(&mut job);
    assert_eq!(job, json!({"id": 3, "title": "t", "rec": {"since": 1, "secs": 9}}));
    let mut job = json!({"id": 3, "thumb": "https://i.example.com/3.jpg"});
    lan::strip_job(&mut job);
    assert_eq!(job["thumb"], "https://i.example.com/3.jpg");
    // 搜台词的结果里每组的素材也一样
    c.lib.set_cues(id, "zh", "site", &[crate::subtitle::Cue { start: 0.0, end: 1.0, text: "今天讲怎么下载视频".into() }]).unwrap();
    let s = lan::cues_search(&c, "下载视频", None, None).unwrap();
    assert_eq!((s["total"].as_u64(), s["groups"][0]["asset"].get("path"), s["groups"][0]["asset"]["id"].as_i64()), (Some(1), None, Some(id)), "{s}");
    assert!(library::cues_search(&c, "下载视频", None, None).unwrap().groups[0].asset.path.is_absolute());

    // 加任务：只认 http / https，来源记成这台手机
    let r = lan::add_request("  https://example.com/a.mp4 ", Some("720p".into()), None, true, None, "iPhone").unwrap();
    assert_eq!((r.url.as_str(), r.quality.as_deref(), r.audio_only, r.origin.as_deref(), r.output_dir, r.raw_args), ("https://example.com/a.mp4", Some("720p"), true, Some("remote:iPhone"), None, None));
    for u in ["file:///etc/passwd", "ftp://x/a.mp4", "javascript:alert(1)", "", "example.com/a.mp4"] {
        assert!(lan::clean_url(u).is_err(), "{u}");
    }
    assert!(lan::clean_url(&format!("https://example.com/{}", "a".repeat(5000))).is_err());
}

#[tokio::test]
async fn find_url_and_small_things() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    let p = c.paths.movies.join("下载过的.mp4");
    std::fs::create_dir_all(&c.paths.movies).unwrap();
    std::fs::write(&p, b"x").unwrap();
    let id = c.lib.add(&NewAsset { kind: "video".into(), title: "下载过的".into(), path: p.clone(), source_url: "https://example.com/watch/1".into(), ..Default::default() }).unwrap();
    assert_eq!(library::find_url(&c, "https://example.com/watch/1").unwrap(), Some(json!({"id": id, "title": "下载过的"})));
    assert_eq!(library::find_url(&c, "https://example.com/watch/2").unwrap(), None);
    let d = library::downloaded(&c.lib, &c.paths, &["https://example.com/nope".into(), "https://example.com/watch/1".into()], None).unwrap();
    assert_eq!((d["found"].as_bool(), d["assetId"].as_i64(), d["kind"].as_str()), (Some(true), Some(id), Some("video")));
    assert_eq!(library::downloaded(&c.lib, &c.paths, &[], None).unwrap(), json!({"found": false}));

    // 素材不存在、文件不在了
    assert_eq!(asset(&c, 9999).unwrap_err().to_string(), tr!("素材不存在"));
    std::fs::remove_file(&p).unwrap();
    assert!(asset(&c, id).is_ok());
    assert_eq!(asset_path(&c, id).unwrap_err().to_string(), tr!("文件已经不在了：{path}", path = p.display()));
    assert!(tasks::concat(&c, vec![id]).await.is_err() && tasks::cut_lines(&c, vec![]).await.is_err());
    // 移除：只去掉记录，自己缓存目录里的缩略图一起删
    library::remove(&c, id).unwrap();
    assert!(c.lib.get(id).unwrap().is_none() && library::remove(&c, id).is_err());

    // 批量清掉失效的：文件不在的去掉，又回来了的留着、文件不动，已经不在库里的算去掉了
    let (gone, back) = (add(&c, "video", "被移走的", "gone.mp4"), add(&c, "video", "又回来的", "back.mp4"));
    let back_path = c.lib.get(back).unwrap().unwrap().path;
    let _ = std::fs::remove_file(c.lib.get(gone).unwrap().unwrap().path);
    std::fs::remove_file(&back_path).unwrap();
    let missing = || library::query(&c, &crate::library::Query { missing: true, ..Default::default() }).unwrap().items.iter().map(|a| a.id).collect::<std::collections::HashSet<_>>();
    assert!(missing().is_superset(&[gone, back].into()));
    // 筛出来以后、确认之前文件回来了
    std::fs::write(&back_path, b"x").unwrap();
    // 看不了在不在的（这里用一圈互相指的链接，读它报错但不是「没有」）：不算失效，也不去掉
    #[cfg(unix)]
    let odd = {
        let odd = add(&c, "video", "看不了的", "odd.mp4");
        let p = c.lib.get(odd).unwrap().unwrap().path;
        std::fs::remove_file(&p).unwrap();
        std::os::unix::fs::symlink(&p, &p).unwrap();
        assert!(!missing().contains(&odd));
        let r = library::remove_missing(&c, &[odd]);
        assert_eq!((r.done.len(), r.back.len(), r.failed.len()), (0, 0, 1));
        assert!(c.lib.get(odd).unwrap().is_some());
        odd
    };
    let r = library::remove_missing(&c, &[gone, back, 9999]);
    assert_eq!((r.done, r.back, r.failed.len()), (vec![gone, 9999], vec![back], 0));
    #[cfg(unix)]
    library::remove(&c, odd).unwrap();
    assert!(c.lib.get(gone).unwrap().is_none() && c.lib.get(back).unwrap().is_some() && back_path.is_file());
    library::remove(&c, back).unwrap();

    // 素材库一页的样子（界面按这几个键读）
    add(&c, "video", "一", "1.mp4");
    let page = serde_json::to_value(library::query(&c, &Default::default()).unwrap()).unwrap();
    assert_eq!(page.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(), ["items", "total", "all", "sites", "tags"]);
    // 启动快照
    let boot = app::boot(&c, "captae").unwrap();
    for k in ["systemLang", "lang", "settings", "jobs", "sniffed", "presets", "libraryCount", "categories", "tools", "calls", "mcpCommand"] {
        assert!(boot.get(k).is_some(), "{k}");
    }
    assert_eq!((boot["libraryCount"].as_u64(), boot["mcpCommand"].as_str()), (Some(1), Some("captae")));
    // 保存位置的说法：没改过是系统文件夹的叫法，改过是路径
    assert!(app::save_dir_label(&c).contains("Captae"));
    c.patch_settings(&json!({"saveDir": "/somewhere/else"})).unwrap();
    assert_eq!(app::save_dir_label(&c), "/somewhere/else");
    let preset = crate::presets::Preset { name: "p".into(), steps: vec!["转为 MP4".into(), "看不懂的一步".into()], agent: true, dir: None };
    assert_eq!(app::preset_check(&preset), [true, false]);
    assert_eq!(tasks::preset_step_event(7, &crate::presets::StepResult { index: 0, step: "转为 MP4".into(), status: "run", detail: String::new(), unknown: false, output: None })["type"], "preset_step");
    assert_eq!(library::import_progress(1, 2), json!({"done": 1, "total": 2}));
}

/// 没有登录存储的入口：常见网站照样列出来（都是没登录），退出只是让 Captae 忘掉
#[tokio::test]
async fn logins_without_a_jar() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    let rows = login::sites(&c, None).await;
    let yt: &Value = rows.iter().find(|r| r["site"] == "youtube").expect("YouTube 默认列出来");
    assert_eq!((yt["state"].as_str(), yt["name"].as_str()), (Some("out"), Some("YouTube")));
    assert!(rows.iter().all(|r| r["state"] == "out"));
    // Captae 记着登录过、存储里已经没有了：写「登录已经失效」
    c.login_mark("youtube", crate::login::How::Login, Some(1));
    let rows = login::sites(&c, None).await;
    assert_eq!(rows.iter().find(|r| r["site"] == "youtube").unwrap()["note"], tr!("登录已经失效，重新登录一次"));
    assert_eq!(login::logout(&c, None, "youtube").await.unwrap(), json!({"site": "youtube", "removed": 0}));
    assert!(c.logins().get("youtube").is_none());
    assert!(login::logout(&c, None, "不是网站").await.is_err());
}

// ------------------------------------------------------------------ 播放器（1.0 第 2 阶段 A 块，ops::player）

/// 打开前查素材：视频、声音放得了，图片不行、文件不在了不行；Captae 生成的字幕写成 SRT，换一条素材时上一条的清掉
#[tokio::test]
async fn player_source_and_external_subs() {
    use crate::subtitle::Cue;
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    let v = add(&c, "video", "有字幕的", "a.mp4");
    let m = add(&c, "audio", "一段声音", "b.mp3");
    let img = add(&c, "image", "一张图", "c.png");
    c.lib.set_cues(v, "zh", "whisper", &[Cue { start: 0.0, end: 1.5, text: "大家好".into() }, Cue { start: 2.0, end: 3.0, text: "开始".into() }]).unwrap();
    c.lib.set_cues(v, "en", "translated", &[Cue { start: 0.0, end: 1.5, text: "Hello".into() }]).unwrap();

    let s = player::source(&c, v).unwrap();
    assert_eq!((s.kind, s.asset.id), ("video", v));
    // 原文在前、翻译的在后（cue_langs 的顺序）
    assert_eq!(s.ext_subs.iter().map(|x| x.lang.as_str()).collect::<Vec<_>>(), ["zh", "en"]);
    let srt = std::fs::read_to_string(&s.ext_subs[0].path).unwrap();
    assert!(srt.contains("00:00:00,000 --> 00:00:01,500\n大家好") && srt.contains("开始"), "{srt}");
    assert!(s.ext_subs[0].path.starts_with(c.paths.work.join("player")));

    // 换一条：没有字幕，上一条的 SRT 清掉了
    let old = s.ext_subs[0].path.clone();
    let s2 = player::source(&c, m).unwrap();
    assert_eq!((s2.kind, s2.ext_subs.len()), ("audio", 0));
    assert!(!old.exists());

    assert!(player::source(&c, img).is_err(), "图片不在这里播放");
    std::fs::remove_file(c.paths.movies.join("a.mp4")).unwrap();
    assert!(player::source(&c, v).is_err(), "文件不在了");
    assert!(player::source(&c, 99999).is_err());
}

/// 轨道在界面上的叫法、截下来的一帧放在哪
#[tokio::test]
async fn player_labels_and_shot_path() {
    let dir = tempfile::tempdir().unwrap();
    let c = core(dir.path()).await;
    crate::i18n::with_lang(crate::i18n::Lang::ZhCn, || {
        assert_eq!(player::sub_lang_label("eng"), "英文");
        assert_eq!(player::sub_lang_label("zh-Hans"), "中文");
        assert_eq!(player::sub_lang_label("und"), "未知语言");
        assert_eq!(player::sub_lang_label("xx"), "XX");
        assert_eq!(player::audio_label(1, Some("eng"), None, Some(2)), "英语 · 立体声");
        assert_eq!(player::audio_label(2, Some("jpn"), Some("导演评论"), Some(6)), "导演评论 · 日语 · 5.1 环绕声");
        assert_eq!(player::audio_label(3, None, None, None), "音轨 3");
        assert_eq!(player::audio_label(1, Some("und"), None, Some(1)), "单声道");
        // 名字只是把声道、语言又说了一遍的不放
        assert_eq!(player::audio_label(1, Some("eng"), Some("立体声"), Some(2)), "英语 · 立体声");
        assert_eq!(player::audio_label(2, Some("eng"), Some("5.1 环绕"), Some(6)), "英语 · 5.1 环绕声");
        assert_eq!(player::audio_label(1, Some("eng"), Some("English"), Some(2)), "英语 · 立体声");
        assert_eq!(player::audio_label(1, Some("eng"), Some("Stereo"), Some(2)), "英语 · 立体声");
        assert_eq!(player::audio_label(1, None, Some("Commentary"), None), "Commentary");
    });
    let v = add(&c, "video", "片子", "片子 4K.mp4");
    let a = asset(&c, v).unwrap();
    let p = player::shot_path(&c, &a, 83.7);
    assert_eq!(p, c.paths.pictures.join("片子 4K 1.23.png"));
    // 同一秒再截一张：不重名
    std::fs::write(&p, b"x").unwrap();
    assert_ne!(player::shot_path(&c, &a, 83.2), p);
    // 没存下来的不进素材库
    assert!(player::shot_done(&c, v, &c.paths.pictures.join("没有.png")).await.is_err());
}
