//! 端到端：本地起一个 HTTP 服务，用 ffmpeg 生成测试视频和 M3U8（含 AES-128 加密和多清晰度），
//! 走真实的 aria2 / yt-dlp / ffmpeg 子进程，验证下载、合并、入库、转换、剪辑、预设和 agent 工具。
//! 需要本机装有 ffmpeg、aria2c、yt-dlp；缺任何一个就跳过。

use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::{HeaderMap, Response, StatusCode};
use axum::routing::get;
use captae_core::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn have(bin: &str) -> bool {
    Command::new(bin).arg(if bin == "ffmpeg" { "-version" } else { "--version" }).output().is_ok()
}

/// 服务器收到过哪些请求（验证续传时不再要已经下好的分片）
static HITS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

async fn serve_file(State(root): State<PathBuf>, AxPath(p): AxPath<String>, h: HeaderMap) -> Response<Body> {
    HITS.lock().unwrap().push(p.clone());
    let path = root.join(&p);
    let Ok(data) = tokio::fs::read(&path).await else { return Response::builder().status(404).body(Body::empty()).unwrap() };
    let ct = match path.extension().and_then(|e| e.to_str()) {
        Some("mp4") => "video/mp4",
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("ts") => "video/mp2t",
        Some("html") => "text/html; charset=utf-8",
        _ => "application/octet-stream",
    };
    if let Some(r) = h.get("range").and_then(|v| v.to_str().ok()).and_then(|r| r.strip_prefix("bytes=")) {
        let (a, b) = r.split_once('-').unwrap();
        let a: usize = a.parse().unwrap_or(0);
        let b: usize = b.parse().unwrap_or(data.len() - 1).min(data.len() - 1);
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header("content-type", ct)
            .header("accept-ranges", "bytes")
            .header("content-range", format!("bytes {a}-{b}/{}", data.len()))
            .body(Body::from(data[a..=b].to_vec()))
            .unwrap();
    }
    Response::builder().header("content-type", ct).header("accept-ranges", "bytes").header("content-length", data.len()).body(Body::from(data)).unwrap()
}

fn ffmpeg(args: &[&str]) {
    let st = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().unwrap();
    assert!(st.success(), "ffmpeg {args:?}");
}

fn fixtures(root: &Path) {
    let s = |p: &str| root.join(p).display().to_string();
    // 6 秒测试视频（有画面变化，便于关键帧）
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", &s("clip.mp4")]);
    // MOV，用来测「MOV → MP4」
    ffmpeg(&["-i", &s("clip.mp4"), "-c", "copy", &s("clip.mov")]);
    // 两个清晰度的 HLS，360p 那条 AES-128 加密
    std::fs::create_dir_all(root.join("hls/360")).unwrap();
    std::fs::create_dir_all(root.join("hls/180")).unwrap();
    std::fs::write(root.join("hls/360/key.bin"), [9u8; 16]).unwrap();
    std::fs::write(root.join("hls/360/keyinfo"), format!("key.bin\n{}\n", s("hls/360/key.bin"))).unwrap();
    ffmpeg(&["-i", &s("clip.mp4"), "-c", "copy", "-f", "hls", "-hls_time", "1", "-hls_playlist_type", "vod", "-hls_key_info_file", &s("hls/360/keyinfo"), "-hls_segment_filename", &s("hls/360/seg%03d.ts"), &s("hls/360/index.m3u8")]);
    // 每秒一个关键帧，才切得出 6 个分片（测续传要用）
    ffmpeg(&["-i", &s("clip.mp4"), "-vf", "scale=320:180", "-c:v", "libx264", "-g", "25", "-keyint_min", "25", "-sc_threshold", "0", "-c:a", "aac", "-f", "hls", "-hls_time", "1", "-hls_playlist_type", "vod", "-hls_segment_filename", &s("hls/180/seg%03d.ts"), &s("hls/180/index.m3u8")]);
    std::fs::write(
        root.join("hls/master.m3u8"),
        "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360\n360/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=300000,RESOLUTION=320x180\n180/index.m3u8\n",
    )
    .unwrap();
    // 分辨率、帧率都不一样、也没有声音的一小段，用来测拼接时的统一重新编码
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=size=320x240:rate=30:duration=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", &s("small.mp4")]);
    // 1 秒的声音，用来测「换一段声音」（比画面短，要补静音）
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=660:duration=1", "-c:a", "libmp3lame", &s("beep.mp3")]);
    // 一个带 <video> 的网页，走 yt-dlp generic 提取器
    std::fs::write(root.join("watch.html"), "<html><head><title>Captae Test Page</title><meta property=\"og:title\" content=\"Captae 测试视频\"></head><body><video src=\"clip.mp4\" controls></video></body></html>").unwrap();
}

async fn done(core: &Core, id: JobId) -> Job {
    tokio::time::timeout(Duration::from_secs(120), core.wait(id)).await.expect("timeout").unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn end_to_end() {
    if !(have("ffmpeg") && have("aria2c") && have("yt-dlp")) {
        eprintln!("skip: ffmpeg/aria2c/yt-dlp not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    std::fs::create_dir_all(&www).unwrap();
    fixtures(&www);
    let app = axum::Router::new().route("/{*p}", get(serve_file)).with_state(www.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

    let paths = Paths::portable(&tmp.path().join("home"));
    paths.ensure().unwrap();
    // 界面语言设成中文：下面的断言是按中文写的，不管这台电脑是什么语言（i18n.rs）
    Settings { pick_seconds: 1, threads: 4, language: "zh-CN".into(), ..Default::default() }.save(&paths.settings()).unwrap();
    let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
    // 显卡编码有自己的测试（ffmpeg.rs）；这里走 libx264，换回普通编码时进度会回到 0，下面「进度只增不减」的断言才对
    core.patch_settings(&json!({"hwEncode": false})).unwrap();
    let mut events = core.subscribe();

    // 1. aria2 直链，MOV → MP4
    let j = core.add(AddRequest { url: format!("{base}/clip.mov"), format: Some("MP4".into()), ..Default::default() }).unwrap();
    assert_eq!(j.eng, Engine::Aria2);
    assert_eq!(j.fmt, "MOV → MP4");
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    let p = j.path.clone().unwrap();
    assert_eq!(p.extension().unwrap(), "mp4");
    assert!(p.starts_with(&paths.movies));
    let a = core.lib.get(j.asset_id.unwrap()).unwrap().unwrap();
    assert_eq!((a.kind.as_str(), a.res.as_str(), a.src.as_str()), ("video", "640×360", "127.0.0.1"));
    assert!(a.thumb.as_ref().unwrap().exists());

    // 2. M3U8：两个清晰度，自动在 1 秒后选最高（360p，加密）
    let j = core.add(AddRequest { url: format!("{base}/hls/master.m3u8"), ..Default::default() }).unwrap();
    assert_eq!(j.eng, Engine::Hls);
    let mut saw_pick = false;
    let jid = j.id;
    let waiter = tokio::spawn({
        let c = core.clone();
        async move { done(&c, jid).await }
    });
    while !waiter.is_finished() {
        if let Ok(Ok(Event::Job { job })) = tokio::time::timeout(Duration::from_millis(200), events.recv()).await {
            if job.id == jid && job.phase == Phase::Pick {
                saw_pick = true;
                assert_eq!(job.vars.len(), 2);
            }
        }
    }
    let j = waiter.await.unwrap();
    assert!(saw_pick);
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    assert!(j.segs.iter().all(|s| *s == SegState::Done));
    assert_eq!(j.fmt, "MP4 · 360p");
    let pr = ffmpeg::probe(&core.toolbox(), j.path.as_ref().unwrap()).await.unwrap();
    assert_eq!(pr.height, Some(360));
    assert!(pr.duration.unwrap() > 5.0);

    // 3. yt-dlp generic 网页提取
    let j = core.add(AddRequest { url: format!("{base}/watch.html"), ..Default::default() }).unwrap();
    assert_eq!(j.eng, Engine::YtDlp);
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    assert!(j.path.as_ref().unwrap().exists());

    // 网页上有哪些字幕：这个测试页没有字幕，读得出来但是空的
    let tracks = subtitle::tracks(&core, &format!("{base}/watch.html")).await.unwrap();
    assert!(tracks.is_empty());

    // 4. 失败的链接给出人话
    let j = core.add(AddRequest { url: format!("{base}/missing.mp4"), ..Default::default() }).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Failed);
    assert!(j.err.as_deref().unwrap().contains("404"), "{:?}", j.err);

    // 5. agent 工具：查询、转换、剪辑、加标签
    let r = agent::call(&core, "Test Agent", "library_query", json!({"type": "video"})).await.unwrap();
    assert_eq!(r["count"], 3);
    let id = r["items"][0]["asset_id"].as_i64().unwrap();
    let r = agent::call(&core, "Test Agent", "convert", json!({"asset_id": id, "format": "MP3"})).await.unwrap();
    assert!(r["path"].as_str().unwrap().ends_with(".mp3"));
    let r = agent::call(&core, "Test Agent", "trim", json!({"asset_id": id, "start": "0:01", "end": 3, "mute": true})).await.unwrap();
    let tp = PathBuf::from(r["path"].as_str().unwrap());
    let pr = ffmpeg::probe(&core.toolbox(), &tp).await.unwrap();
    assert!(!pr.has_audio);
    assert!((pr.duration.unwrap() - 2.0).abs() < 1.2);
    let r = agent::call(&core, "Test Agent", "library_add_tag", json!({"asset_id": id, "tags": ["参考"]})).await.unwrap();
    assert_eq!(r["tags"], json!(["参考"]));
    // 高级参数在普通模式下被拒绝
    let e = agent::call(&core, "Test Agent", "convert", json!({"asset_id": id, "format": "MP4", "ffmpeg_args": ["-crf", "30"]})).await.unwrap_err();
    assert!(e.to_string().starts_with("ADVANCED_MODE_OFF"));
    // 调用记录
    let calls = core.lib.calls(10).unwrap();
    assert!(calls.iter().any(|c| c.tool == "captae.trim" && c.st == "ok" && c.who == "Test Agent"));
    assert!(calls.iter().any(|c| c.st == "err"));

    // 5b. 拼接：编码、分辨率一样的两段直接接起来（agent 工具，一个用 id、一个用路径）
    let r = agent::call(&core, "Test Agent", "concat", json!({"inputs": [id, a.path.display().to_string()]})).await.unwrap();
    let cp = PathBuf::from(r["path"].as_str().unwrap());
    assert!(cp.file_name().unwrap().to_string_lossy().contains("(拼接)"));
    let pr = ffmpeg::probe(&core.toolbox(), &cp).await.unwrap();
    assert!((pr.duration.unwrap() - 12.0).abs() < 0.6, "{:?}", pr.duration);
    assert_eq!((pr.width, pr.height, pr.has_audio), (Some(640), Some(360), true));
    assert_eq!(core.lib.get(r["asset_id"].as_i64().unwrap()).unwrap().unwrap().parent_id, Some(id));
    assert!(agent::call(&core, "Test Agent", "concat", json!({"inputs": [id]})).await.is_err());
    // 分辨率、帧率不同，第二段还没有声音：以第一段为准重新编码，补静音
    let mut last = 0.0;
    let cp = ffmpeg::concat(&core.toolbox(), &[a.path.clone(), www.join("small.mp4")], Some(tmp.path()), |p| {
        assert!(p >= last);
        last = p;
    })
    .await
    .unwrap();
    assert_eq!(cp.extension().unwrap(), "mp4");
    let pr = ffmpeg::probe(&core.toolbox(), &cp).await.unwrap();
    assert_eq!((pr.width, pr.height, pr.has_audio), (Some(640), Some(360), true));
    assert!((pr.duration.unwrap() - 8.0).abs() < 0.6, "{:?}", pr.duration);
    assert!((pr.fps.unwrap() - 25.0).abs() < 0.1);
    assert_eq!(last, 1.0);

    // 5c. 换一段声音：画面 0–4 秒，换上 1 秒的 MP3，不够的补静音，长度跟画面走
    let o = ffmpeg::TrimOpts { start: 0.0, end: 4.0, replace_audio: Some(www.join("beep.mp3")), ..Default::default() };
    let rp = ffmpeg::trim(&core.toolbox(), &a.path, &o, Some(tmp.path()), vec![], |_| {}).await.unwrap();
    let pr = ffmpeg::probe(&core.toolbox(), &rp).await.unwrap();
    assert!(pr.has_audio);
    assert_eq!(pr.acodec.as_deref(), Some("aac"));
    assert!((pr.duration.unwrap() - 4.0).abs() < 0.6, "{:?}", pr.duration);
    // 精确剪切（重新编码），可以精确到 0.1 秒
    let o = ffmpeg::TrimOpts { start: 1.3, end: 2.8, precise: true, ..Default::default() };
    let rp = ffmpeg::trim(&core.toolbox(), &a.path, &o, Some(tmp.path()), vec![], |_| {}).await.unwrap();
    assert!(rp.file_name().unwrap().to_string_lossy().contains("0.01,3-0.02,8"), "{rp:?}");
    let pr = ffmpeg::probe(&core.toolbox(), &rp).await.unwrap();
    assert!((pr.duration.unwrap() - 1.5).abs() < 0.15, "{:?}", pr.duration);
    // 剪辑面板的胶片条和声音波形
    let frames = ffmpeg::strip_frames(&core.toolbox(), &a.path, 6.0, &tmp.path().join("strip"), 5).await.unwrap();
    assert_eq!(frames.len(), 5);
    let peaks = ffmpeg::peaks(&core.toolbox(), &www.join("beep.mp3"), 32).await.unwrap();
    assert_eq!(peaks.len(), 32);
    assert!(peaks.iter().cloned().fold(0.0f32, f32::max) > 0.99);
    // 转换：画质设置按编码生效，输出名和界面上显示的一致
    let want = ffmpeg::convert_out_path(&a.path, "MP4", None).unwrap();
    let o = ffmpeg::ConvertOpts { height: Some(180), quality: ffmpeg::Quality::Small };
    let cv = ffmpeg::convert_with(&core.toolbox(), &a.path, "MP4", None, &o, vec![], |_| {}).await.unwrap();
    assert_eq!(cv, want);
    assert_eq!(ffmpeg::probe(&core.toolbox(), &cv).await.unwrap().height, Some(180));
    // 烧录字幕：TXT 直接拒绝；ffmpeg 带 libass 时实际烧一次（Homebrew 的 ffmpeg 不带）
    let txt = tmp.path().join("s.txt");
    std::fs::write(&txt, "hello").unwrap();
    assert!(ffmpeg::burn_subtitles(&core.toolbox(), &a.path, &txt, |_| {}).await.is_err());
    if ffmpeg::has_filter(&core.toolbox(), "subtitles").await {
        let cues = vec![subtitle::Cue { start: 0.5, end: 2.0, text: "你好".into() }];
        match subtitle::burn(&core, &a.path, &cues, |_| {}).await {
            Ok(b) => assert!(b.exists()),
            // Linux 上没装中日韩字体（Docker 的 Ubuntu 镜像）：不烧出满屏方框，先说清楚（issue #5）
            Err(e) if cfg!(target_os = "linux") && e.to_string().contains("fonts-noto-cjk") => {}
            Err(e) => panic!("{e:#}"),
        }
    }

    // 6. 预设「参考片段」：下载 1080p → 只留前 30 秒 → 去掉声音 → 转为 WebM（对本地文件跑下载后的步骤）
    let p = core.preset("参考片段").unwrap();
    let outs = presets::run_post(&core, &p, id, None).await.unwrap();
    assert!(outs.last().unwrap().extension().unwrap() == "webm");

    // 7. 关键帧 + Share 打包（没有语音识别组件时也能出结果）
    let frames = ffmpeg::keyframes(&core.toolbox(), &a.path, &tmp.path().join("kf"), 6, a.duration).await.unwrap();
    assert!(!frames.is_empty() && frames.len() <= 6);

    // 8. 暂停和继续（aria2 断点续传）
    let j = core.add(AddRequest { url: format!("{base}/clip.mp4"), ..Default::default() }).unwrap();
    core.act(j.id, JobAction::Pause).unwrap();
    assert_eq!(core.job(j.id).unwrap().state, JobState::Pause);
    core.act(j.id, JobAction::Resume).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?}", j.log);

    // 9. M3U8 续传：暂停前已经下好的分片（按引擎的命名放在工作目录里）不再向服务器要，拼出来的文件完整
    let media = format!("{base}/hls/180/index.m3u8");
    let segs = std::fs::read_dir(www.join("hls/180")).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".ts")).count();
    assert!(segs >= 5, "{segs}");
    // 分片目录按链接的 SHA-256 命名、里面记着是哪条链接的（2026-10 安全扫描 F13、F14 以后）：先照引擎开始下这条列表时那样认领，
    // 再放进「上次下好的」分片。没认领过的目录里的分片不会被接着用（queue::tests::planted_segments_are_not_reused）
    let work = captae_core::engine::hls::work_dir(&paths, &media);
    captae_core::engine::hls::claim_work(&work, &media, None).await.unwrap();
    let work = work.join("v");
    std::fs::create_dir_all(&work).unwrap();
    for i in 0..3 {
        std::fs::copy(www.join(format!("hls/180/seg{i:03}.ts")), work.join(format!("{i:05}.seg"))).unwrap();
    }
    HITS.lock().unwrap().clear();
    let j = core.add(AddRequest { url: media.clone(), ..Default::default() }).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?}", j.log);
    let hits = HITS.lock().unwrap().clone();
    for i in 0..3 {
        assert!(!hits.iter().any(|h| h.ends_with(&format!("seg{i:03}.ts"))), "已经下好的第 {i} 片又要了一次：{hits:?}");
    }
    assert_eq!(hits.iter().filter(|h| h.ends_with(".ts")).count(), segs - 3, "{hits:?}");
    let pr = ffmpeg::probe(&core.toolbox(), j.path.as_ref().unwrap()).await.unwrap();
    assert!(pr.duration.unwrap_or(0.0) > 5.0, "{pr:?}");
}

/// issue #4：只下一段。网页交给 yt-dlp `--download-sections`；直链、M3U8 整个下完再截出这一段，只留片段
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn section_download() {
    if !(have("ffmpeg") && have("aria2c") && have("yt-dlp")) {
        eprintln!("skip: ffmpeg/aria2c/yt-dlp not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    std::fs::create_dir_all(&www).unwrap();
    fixtures(&www);
    let app = axum::Router::new().route("/{*p}", get(serve_file)).with_state(www.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let paths = Paths::portable(&tmp.path().join("home"));
    paths.ensure().unwrap();
    Settings { pick_seconds: 1, threads: 4, language: "zh-CN".into(), ..Default::default() }.save(&paths.settings()).unwrap();
    let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
    // 显卡编码有自己的测试（ffmpeg.rs）；这里走 libx264，换回普通编码时进度会回到 0，下面「进度只增不减」的断言才对
    core.patch_settings(&json!({"hwEncode": false})).unwrap();
    let dur = |p: PathBuf| {
        let c = core.clone();
        async move { ffmpeg::probe(&c.toolbox(), &p).await.unwrap().duration.unwrap() }
    };
    let leftovers = |dir: &Path| std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| !n.starts_with('.')).collect::<Vec<_>>()).unwrap_or_default();

    // 1. 网页（yt-dlp）：1–4 秒，精确剪切
    let sec = |start: f64, end: Option<f64>, precise: bool| Some(model::Section { start, end, precise });
    let j = core.add(AddRequest { url: format!("{base}/watch.html"), section: sec(1.0, Some(4.0), true), ..Default::default() }).unwrap();
    assert_eq!(j.section, sec(1.0, Some(4.0), true));
    assert!(j.fmt.ends_with(" · 只下 0:01–0:04"), "{}", j.fmt);
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    let p = j.path.clone().unwrap();
    assert!(p.file_name().unwrap().to_string_lossy().ends_with(" 0.01-0.04.mp4"), "{p:?}");
    let d = dur(p.clone()).await;
    assert!((d - 3.0).abs() < 0.6, "网页片段 {d} 秒");
    let a = core.lib.get(j.asset_id.unwrap()).unwrap().unwrap();
    assert!(a.title.ends_with(" 0:01–0:04"), "{}", a.title);
    // 只下了一段：插件、发给 AI 按链接查时不算「下载过了」
    assert!(a.clip && core.lib.find_by_url(&format!("{base}/watch.html"), true).unwrap().is_none());

    // 2. 直链（aria2）：2 秒到结尾，整个下完再截，只留片段
    let out = tmp.path().join("direct");
    let j = core.add(AddRequest { url: format!("{base}/clip.mp4"), section: sec(2.0, None, true), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    let d = dur(j.path.clone().unwrap()).await;
    assert!((d - 4.0).abs() < 0.6, "直链片段 {d} 秒");
    assert_eq!(leftovers(&out), vec![j.path.as_ref().unwrap().file_name().unwrap().to_string_lossy().to_string()], "整个文件删掉了");

    // 3. M3U8：0–2 秒（按关键帧，180p 那条每秒一个关键帧）
    let out = tmp.path().join("hls");
    let j = core.add(AddRequest { url: format!("{base}/hls/180/index.m3u8"), section: sec(0.0, Some(2.0), false), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    let d = dur(j.path.clone().unwrap()).await;
    assert!((d - 2.0).abs() < 0.6, "M3U8 片段 {d} 秒");
    assert_eq!(leftovers(&out).len(), 1);

    // 4. AI 助手的下载工具：start / end，结果里写着哪一段
    let r = agent::call(&core, "Test Agent", "download", json!({"url": format!("{base}/clip.mp4"), "start": "0:03", "end": 5, "precise": true, "output_dir": tmp.path().join("agent").display().to_string()})).await.unwrap();
    assert_eq!(r["section"], json!({"start": 3.0, "end": 5.0, "precise": true}), "{r}");
    assert!((r["duration"].as_f64().unwrap() - 2.0).abs() < 0.6, "{r}");
    let e = agent::call(&core, "Test Agent", "download", json!({"url": format!("{base}/clip.mp4"), "start": 5, "end": 3})).await.unwrap_err();
    assert!(e.to_string().starts_with("BAD_ARGS"), "{e}");

    // 5. 开始时间超过了视频的长度：失败，不留文件
    let out = tmp.path().join("late");
    let j = core.add(AddRequest { url: format!("{base}/clip.mp4"), section: sec(60.0, None, false), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Failed);
    assert!(j.err.as_deref().unwrap().contains("超过了视频的长度"), "{:?}", j.err);
    assert!(leftovers(&out).is_empty(), "{:?}", leftovers(&out));
    // 录直播不能只下一段
    assert!(core.add(AddRequest { url: format!("{base}/clip.mp4"), section: sec(1.0, None, false), record_live: true, ..Default::default() }).is_err());

    // 6. 从 0 开始、结束超过了视频的长度：就是整个视频，按整个下载（不标片段，fmt 里的「只下 …」去掉，存进 queue.json 的也没有时间段）
    let out = tmp.path().join("whole");
    let j = core.add(AddRequest { url: format!("{base}/clip.mp4"), section: sec(0.0, Some(600.0), false), output_dir: Some(out.clone()), ..Default::default() }).unwrap();
    assert!(j.fmt.contains("只下"), "{}", j.fmt);
    let j = done(&core, j.id).await;
    assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
    assert!(j.section.is_none() && j.req.section.is_none(), "{:?}", j.section);
    assert!(!j.fmt.contains("只下"), "{}", j.fmt);
    let a = core.lib.get(j.asset_id.unwrap()).unwrap().unwrap();
    assert!(!a.clip && !a.title.contains('–'), "{} {}", a.clip, a.title);
    let full = dur(www.join("clip.mp4")).await;
    assert!((dur(j.path.clone().unwrap()).await - full).abs() < 0.6, "整个视频");
}

/// 标题一样的两条视频各是各的文件、各是各的素材。yt-dlp 的文件名只有标题：第二条它看到同名的文件就不下、直接给出第一条的，
/// 原来 Captae 照收（把第一条素材的来源换成第二条的链接，内容还是第一条）。同一条链接再下一次才是「直接用已有的」
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_title_videos_do_not_share_a_file() {
    if !(have("ffmpeg") && have("yt-dlp")) {
        eprintln!("skip: ffmpeg/yt-dlp not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    std::fs::create_dir_all(&www).unwrap();
    let s = |p: &str| www.join(p).display().to_string();
    // 两段不一样长的片子（6 秒、3 秒），两个网页，标题一样
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", &s("one.mp4")]);
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=size=320x180:rate=25:duration=3", "-f", "lavfi", "-i", "sine=frequency=880:duration=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", &s("two.mp4")]);
    for (page, clip, title) in [("a.html", "one.mp4", "Video by someone"), ("b.html", "two.mp4", "Video by someone"), ("talk.html", "one.mp4", "Talk")] {
        std::fs::write(www.join(page), format!("<html><head><title>{title}</title><meta property=\"og:title\" content=\"{title}\"></head><body><video src=\"{clip}\" controls></video></body></html>")).unwrap();
    }
    let app = axum::Router::new().route("/{*p}", get(serve_file)).with_state(www.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let paths = Paths::portable(&tmp.path().join("home"));
    paths.ensure().unwrap();
    Settings { pick_seconds: 1, threads: 4, language: "zh-CN".into(), ..Default::default() }.save(&paths.settings()).unwrap();
    let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
    core.patch_settings(&json!({"hwEncode": false})).unwrap();

    let get_as = |page: &'static str, audio: Option<&'static str>| {
        let (core, base) = (core.clone(), base.clone());
        async move {
            let j = core.add(AddRequest { url: format!("{base}/{page}"), audio_only: audio.is_some(), format: audio.map(str::to_string), ..Default::default() }).unwrap();
            assert_eq!(j.eng, Engine::YtDlp);
            let j = done(&core, j.id).await;
            assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
            j
        }
    };
    let get = |page: &'static str| get_as(page, None);
    let dur = |p: PathBuf| {
        let core = core.clone();
        async move { ffmpeg::probe(&core.toolbox(), &p).await.unwrap().duration.unwrap_or(0.0) }
    };
    let a = get("a.html").await;
    let b = get("b.html").await;
    let (pa, pb) = (a.path.clone().unwrap(), b.path.clone().unwrap());
    assert_ne!(pa, pb, "标题一样的两条视频不共用一个文件");
    assert_ne!(a.asset_id, b.asset_id, "也各是各的素材");
    assert!((dur(pa.clone()).await - 6.0).abs() < 0.5 && (dur(pb.clone()).await - 3.0).abs() < 0.5, "内容各是各的：{pa:?} {pb:?}");
    let first = core.lib.get(a.asset_id.unwrap()).unwrap().unwrap();
    assert!(first.url.ends_with("/a.html") && first.path == pa, "第一条素材没被第二条改掉：{} {:?}", first.url, first.path);
    assert!(!b.log.iter().any(|l| l.1.contains("直接用它")), "第二条是真的下了一遍：{:?}", b.log);

    // 同一条链接再下一次：才是直接用已有的那个文件，写一句说明，素材还是那一条
    let again = get("a.html").await;
    assert_eq!((again.path.clone(), again.asset_id), (Some(pa.clone()), a.asset_id));
    assert!(again.log.iter().any(|l| l.1.contains("直接用它")), "{:?}", again.log);
    // 第二条再下一次：用的是带编号的那个文件
    let again = get("b.html").await;
    assert_eq!((again.path.clone(), again.asset_id), (Some(pb.clone()), b.asset_id));
    assert_eq!(core.lib.count().unwrap(), 2);

    // 保存位置里原来就有的同名文件（不在素材库里：用户自己的、从库里拿掉了文件还留着的）：不拿来当成品，也绝不删
    //（2026-12-08 安全扫描 F15：原来拿它当这次下的，时长对不上就当「只有试看」删掉）
    let mine = pa.with_file_name("Talk.mp4");
    std::fs::copy(&pb, &mine).unwrap();
    let before = std::fs::read(&mine).unwrap();
    let t = get("talk.html").await;
    assert!(t.path.as_ref().unwrap() != &mine && (dur(t.path.clone().unwrap()).await - 6.0).abs() < 0.5, "真的下了一份，另取名字：{:?}", t.path);
    assert!(std::fs::read(&mine).unwrap() == before && core.lib.by_path(&mine).unwrap().is_none());
    // 同一条先存 M4A、再存 MP3：两个都在（原来 yt-dlp 转 MP3 时把前面那个 M4A 当成中间文件删了）
    let m4a = get_as("talk.html", Some("M4A")).await.path.unwrap();
    let kept = std::fs::read(&m4a).unwrap();
    let mp3 = get_as("talk.html", Some("MP3")).await.path.unwrap();
    assert_eq!((m4a.extension().unwrap().to_str(), mp3.extension().unwrap().to_str()), (Some("m4a"), Some("mp3")));
    assert!(std::fs::read(&m4a).is_ok_and(|b| b == kept) && mp3.exists());
    assert!(!m4a.parent().unwrap().join(".captae-tmp").exists() && !mine.parent().unwrap().join(".captae-tmp").exists(), "中间目录删掉了");
}

/// 自定义文件名（带子文件夹）、下好的文件里写标题、作者、日期、封面、章节（naming.rs、tagging.rs）
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn custom_names_and_file_info() {
    if !(have("ffmpeg") && have("yt-dlp")) {
        eprintln!("skip: ffmpeg/yt-dlp not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    std::fs::create_dir_all(&www).unwrap();
    fixtures(&www);
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=size=640x360", "-frames:v", "1", &www.join("cover.jpg").display().to_string()]);
    let ld = |cover: &str| {
        json!({"@context": "https://schema.org", "@type": "VideoObject", "name": "标题: 一/二", "contentUrl": "clip.mp4", "thumbnailUrl": cover, "uploadDate": "2026-05-06T12:00:00Z", "author": {"@type": "Person", "name": "某某工作室"},
               "hasPart": [{"@type": "Clip", "name": "开头", "startOffset": 0, "endOffset": 2}, {"@type": "Clip", "name": "正片", "startOffset": 2, "endOffset": 6}]})
    };
    let app = axum::Router::new().route("/{*p}", get(serve_file)).with_state(www.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    for (page, cover) in [("v.html", "cover.jpg"), ("w.html", "missing.jpg")] {
        let mut v = ld(&format!("{base}/{cover}"));
        v["contentUrl"] = json!(format!("{base}/clip.mp4"));
        std::fs::write(www.join(page), format!("<html><head><title>x</title><script type=\"application/ld+json\">{v}</script></head><body></body></html>")).unwrap();
    }
    let paths = Paths::portable(&tmp.path().join("home"));
    paths.ensure().unwrap();
    Settings { pick_seconds: 1, threads: 4, language: "zh-CN".into(), ..Default::default() }.save(&paths.settings()).unwrap();
    let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
    core.patch_settings(&json!({"hwEncode": false, "nameTemplate": "{author}/{date} {title} {quality}"})).unwrap();
    let run = |r: AddRequest| {
        let core = core.clone();
        async move {
            let j = core.add(r).unwrap();
            let j = done(&core, j.id).await;
            assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
            j
        }
    };
    let page = |p: &str| AddRequest { url: format!("{base}/{p}"), ..Default::default() };
    // 标签、封面、章节
    let look = |p: &Path| -> serde_json::Value {
        let o = Command::new("ffprobe").args(["-v", "error", "-show_format", "-show_streams", "-show_chapters", "-of", "json"]).arg(p).output().unwrap();
        serde_json::from_slice(&o.stdout).unwrap()
    };
    let covers = |v: &serde_json::Value| v["streams"].as_array().unwrap().iter().filter(|s| s["disposition"]["attached_pic"] == 1).count();
    let marks = |v: &serde_json::Value| v["chapters"].as_array().unwrap().iter().map(|c| c["tags"]["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    let a = run(page("v.html")).await;
    let pa = a.path.clone().unwrap();
    assert_eq!(pa, paths.movies.join("某某工作室/2026-05-06 标题： 一⧸二 360p.mp4"), "{:?}", a.log);
    let v = look(&pa);
    let tags = &v["format"]["tags"];
    assert_eq!((tags["title"].as_str(), tags["artist"].as_str(), tags["date"].as_str()), (Some("标题: 一/二"), Some("某某工作室"), Some("2026-05-06")));
    assert_eq!((covers(&v), marks(&v)), (1, vec!["开头".to_string(), "正片".to_string()]));
    // 只留成品，没有临时文件
    let files = |d: &Path| std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect::<Vec<_>>();
    assert_eq!(files(pa.parent().unwrap()).len(), 1, "{:?}", files(pa.parent().unwrap()));

    // 同一条再下一次：认得子文件夹里的那个，直接用
    let again = run(page("v.html")).await;
    assert_eq!((again.path.clone(), again.asset_id), (Some(pa.clone()), a.asset_id), "{:?}", again.log);

    // 只下后半段：时间接在名字最后，章节挪到这一段自己的时间上
    let s = run(AddRequest { section: Some(model::Section { start: 1.0, end: Some(5.0), precise: true }), ..page("v.html") }).await;
    let ps = s.path.clone().unwrap();
    assert_eq!(ps.file_name().unwrap().to_string_lossy(), "2026-05-06 标题： 一⧸二 360p 0.01-0.05.mp4");
    let v = look(&ps);
    let at: f64 = v["chapters"][1]["start_time"].as_str().unwrap().parse().unwrap();
    assert!(marks(&v).len() == 2 && (at - 1.0).abs() < 0.05, "{}", v["chapters"]);

    // 封面下不到：照样下完，只是没有封面。同名的另一条带上编号，不覆盖
    let w = run(page("w.html")).await;
    let pw = w.path.clone().unwrap();
    let v = look(&pw);
    assert!(pw != pa && pw.parent() == pa.parent() && covers(&v) == 0 && v["format"]["tags"]["title"] == "标题: 一/二", "{pw:?}");

    // M3U8：插件带来的网页标题写进文件，清晰度是选的那档
    let m = run(AddRequest { page_title: Some("一集".into()), quality: Some("180p".into()), ..page("hls/master.m3u8") }).await;
    let pm = m.path.clone().unwrap();
    assert_eq!(pm, paths.movies.join("一集 180p.mp4"));
    assert_eq!(look(&pm)["format"]["tags"]["title"], "一集");

    // 直链：名字和内容都是网站给的，一个字节不动
    let d = run(page("clip.mp4")).await;
    let pd = d.path.clone().unwrap();
    assert_eq!((pd.clone(), std::fs::read(&pd).unwrap() == std::fs::read(www.join("clip.mp4")).unwrap()), (paths.movies.join("clip.mp4"), true));

    // 关掉「写进文件」、名字换回默认：和以前一样
    core.patch_settings(&json!({"embedInfo": false, "nameTemplate": ""})).unwrap();
    let n = run(AddRequest { audio_only: true, format: Some("M4A".into()), ..page("v.html") }).await;
    let pn = n.path.clone().unwrap();
    assert_eq!(pn.file_name().unwrap().to_string_lossy(), "标题： 一⧸二.m4a");
    assert_eq!(covers(&look(&pn)), 0);
}
