//! ffmpeg 用不了时（设置里的路径失效、被杀毒软件拦住或删掉），画面和声音分开的视频照样下得成。
//! yt-dlp 这时只警告一句，留下两个没合并的文件，退出码还是 0；原来 Captae 接着去挪那个没做出来的文件，报「系统找不到指定的文件」。
//! 单独一个测试程序：要改 PATH，不能和别的测试放在一个进程里。需要本机装有 ffmpeg、yt-dlp，缺了就跳过。

use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::Response;
use captae_core::*;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn found(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))).find(|p| p.is_file())
}

fn ffmpeg(args: &[&str]) {
    assert!(Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().unwrap().success(), "ffmpeg {args:?}");
}

async fn finished(core: &Core, id: JobId) -> Job {
    for _ in 0..600 {
        let j = core.job(id).unwrap();
        if matches!(j.state, JobState::Done | JobState::Failed) {
            return j;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("没下完：{:?}", core.job(id));
}

async fn serve_file(State(root): State<PathBuf>, AxPath(p): AxPath<String>) -> Response<Body> {
    let ct = match p.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("mpd") => "application/dash+xml",
        _ => "application/octet-stream",
    };
    match tokio::fs::read(root.join(&p)).await {
        Ok(d) => Response::builder().header("content-type", ct).header("content-length", d.len()).body(Body::from(d)).unwrap(),
        Err(_) => Response::builder().status(404).body(Body::empty()).unwrap(),
    }
}

/// 像 YouTube 那样画面、声音各一个地址的 DASH 视频
fn fixtures(www: &Path) {
    let s = |p: &str| www.join(p).display().to_string();
    let frag = ["-movflags", "+frag_keyframe+empty_moov+default_base_moof+dash"];
    ffmpeg(&[&["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "25"][..], &frag, &[&s("v.mp4")]].concat());
    ffmpeg(&[&["-f", "lavfi", "-i", "sine=frequency=440:duration=4", "-c:a", "aac", "-frag_duration", "1000000"][..], &frag, &[&s("a.m4a")]].concat());
    std::fs::write(
        www.join("clip.mpd"),
        r#"<?xml version="1.0"?><MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT4S" profiles="urn:mpeg:dash:profile:isoff-on-demand:2011"><Period>
<AdaptationSet mimeType="video/mp4"><Representation id="137" codecs="avc1.64001e" width="640" height="360" bandwidth="500000"><BaseURL>v.mp4</BaseURL></Representation></AdaptationSet>
<AdaptationSet mimeType="audio/mp4"><Representation id="140" codecs="mp4a.40.2" audioSamplingRate="44100" bandwidth="128000"><BaseURL>a.m4a</BaseURL></Representation></AdaptationSet>
</Period></MPD>"#,
    )
    .unwrap();
    for (n, title) in [("one", "电机启动，清晰易懂"), ("two", "Second"), ("three", "Third")] {
        std::fs::write(www.join(format!("{n}.html")), format!("<html><head><title>{title}</title></head><body><video><source src=\"clip.mpd\" type=\"application/dash+xml\"></video></body></html>")).unwrap();
    }
}

#[test]
fn separate_streams_are_joined_without_ffmpeg() {
    let (Some(real), Some(probe), Some(ytdlp)) = (found("ffmpeg"), found("ffprobe"), found("yt-dlp")) else {
        eprintln!("skip: ffmpeg/yt-dlp not installed");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    let out = tmp.path().join("out");
    std::fs::create_dir_all(&www).unwrap();
    fixtures(&www);
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(async {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let app = axum::Router::new().route("/{*p}", axum::routing::get(serve_file)).with_state(www.clone());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let paths = Paths::portable(&tmp.path().join("home"));
        paths.ensure().unwrap();
        let gone = tmp.path().join("gone").join("ffmpeg").display().to_string();
        Settings { pick_seconds: 1, language: "zh-CN".into(), ffmpeg_path: gone, ytdlp_path: ytdlp.display().to_string(), save_dir: out.display().to_string(), ..Default::default() }.save(&paths.settings()).unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let get = |page: &'static str, format: Option<&'static str>| {
            let (core, base) = (core.clone(), base.clone());
            async move {
                let j = core.add(AddRequest { url: format!("{base}/{page}.html"), format: format.map(str::to_string), ..Default::default() }).unwrap();
                finished(&core, j.id).await
            }
        };
        let check = |p: &Path| {
            let o = Command::new(&probe).args(["-v", "error", "-show_entries", "stream=codec_type:format=duration", "-of", "csv=p=0"]).arg(p).output().unwrap();
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            assert!(s.contains("video") && s.contains("audio") && s.lines().any(|l| l.parse::<f64>().is_ok_and(|d| (d - 4.0).abs() < 0.2)), "{}: {s}", p.display());
            let o = Command::new(&real).args(["-v", "error", "-i"]).arg(p).args(["-f", "null", "-"]).output().unwrap();
            assert!(o.status.success() && o.stderr.is_empty(), "从头到尾解得开：{}", String::from_utf8_lossy(&o.stderr));
        };
        // yt-dlp 给网页里找到的视频标题后面加 (1)
        let names = || {
            let mut v: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            v.sort();
            v
        };

        // 设置里的 ffmpeg 没了，PATH 里还有一份：改用它，说一句
        let j = get("one", None).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
        assert!(j.log.iter().any(|l| l.1.contains("这次改用")), "{:?}", j.log);
        check(j.path.as_ref().unwrap());

        // 哪里都没有：Captae 自己合成 MP4
        std::env::set_var("CAPTAE_TEST_PATH_ONLY", "1");
        std::env::set_var("PATH", tmp.path().join("empty"));
        let j = get("two", None).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
        assert!(j.log.iter().any(|l| l.1.contains("自己合并")), "{:?}", j.log);
        check(j.path.as_ref().unwrap());

        // 自己合不了的（要 MKV）：说清楚是 ffmpeg 的问题，下好的两个文件留着
        let j = get("three", Some("MKV")).await;
        assert_eq!((j.state, j.fail.as_ref().map(|f| f.code)), (JobState::Failed, Some(errors::ErrorCode::Tool)), "{:?} {:?}", j.fail, j.log);
        assert_eq!(names(), [".captae-tmp", "Second (1).mp4", "电机启动，清晰易懂 (1).mp4"]);
        // ffmpeg 修好以后重试：不重下，合好，保存位置里不留零碎
        std::env::set_var("PATH", real.parent().unwrap());
        core.act(j.id, JobAction::Retry).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let j = finished(&core, j.id).await;
        assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
        check(j.path.as_ref().unwrap());
        assert_eq!(names(), ["Second (1).mp4", "Third (1).mkv", "电机启动，清晰易懂 (1).mp4"]);
    });
}
