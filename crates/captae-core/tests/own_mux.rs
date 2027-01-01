//! 设置里打开「由 Captae 自己装成 MP4」（ownMux）以后：M3U8 和画面、声音分开的视频都不用 FFmpeg 装，结果和 FFmpeg 装的对得上；
//! 自己装不对的（AC-3 的声音）自动换回 FFmpeg。需要本机装有 ffmpeg、yt-dlp，缺了就跳过。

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

/// 每一路的编码、帧数，解出来的每一帧画面、整段声音的校验值，和两路各自从第几秒开始。
/// 比解出来的，不比压缩的数据：FFmpeg 会把 TS 里的分隔标记（AUD）、重复的参数集留在每一帧里，Captae 去掉了，画面是一样的
fn inside(p: &Path) -> (String, Vec<f64>) {
    let show = |what: &str| {
        let o = Command::new("ffprobe").args(["-v", "error", "-count_packets", "-show_entries", what, "-of", "csv=p=0"]).arg(p).output().unwrap();
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    let md5 = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:v", "-map", "0:a", "-fps_mode", "passthrough", "-f", "streamhash", "-hash", "md5", "-"]).output().unwrap();
    assert!(md5.status.success(), "{}", String::from_utf8_lossy(&md5.stderr));
    let starts = show("stream=start_time").lines().filter_map(|l| l.trim_matches(',').parse().ok()).collect();
    (show("stream=codec_name,nb_read_packets,width,height") + &String::from_utf8_lossy(&md5.stdout), starts)
}

fn decodes(p: &Path) {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-f", "null", "-"]).output().unwrap();
    assert!(o.status.success() && o.stderr.is_empty(), "从头到尾解得开：{}", String::from_utf8_lossy(&o.stderr));
}

fn fixtures(www: &Path) {
    let s = |p: &str| www.join(p).display().to_string();
    let v = ["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25:duration=6", "-f", "lavfi", "-i", "sine=frequency=440:duration=6", "-c:v", "libx264", "-bf", "2", "-pix_fmt", "yuv420p", "-g", "50"];
    let hls = ["-f", "hls", "-hls_time", "2", "-hls_list_size", "0"];
    ffmpeg(&[&v[..], &["-c:a", "aac"], &hls, &["-hls_segment_filename", &s("t%d.ts"), &s("ts.m3u8")]].concat());
    ffmpeg(&[&v[..], &["-c:a", "ac3"], &hls, &["-hls_segment_filename", &s("c%d.ts"), &s("ac3.m3u8")]].concat());
    let frag = ["-movflags", "+frag_keyframe+empty_moov+default_base_moof+dash"];
    ffmpeg(&[&v[..4], &v[8..], &frag, &[&s("v.mp4")]].concat());
    ffmpeg(&[&v[4..8], &["-c:a", "aac", "-frag_duration", "1000000"], &frag, &[&s("a.m4a")]].concat());
    std::fs::write(
        www.join("clip.mpd"),
        r#"<?xml version="1.0"?><MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT6S" profiles="urn:mpeg:dash:profile:isoff-on-demand:2011"><Period>
<AdaptationSet mimeType="video/mp4"><Representation id="137" codecs="avc1.64001e" width="640" height="360" bandwidth="500000"><BaseURL>v.mp4</BaseURL></Representation></AdaptationSet>
<AdaptationSet mimeType="audio/mp4"><Representation id="140" codecs="mp4a.40.2" audioSamplingRate="44100" bandwidth="128000"><BaseURL>a.m4a</BaseURL></Representation></AdaptationSet>
</Period></MPD>"#,
    )
    .unwrap();
    // 网页里的视频：分开的画面和声音；只有一路的 M3U8（交给 yt-dlp 下）
    std::fs::write(www.join("dash.html"), "<html><head><title>dash</title></head><body><video><source src=\"clip.mpd\" type=\"application/dash+xml\"></video></body></html>").unwrap();
    std::fs::write(www.join("hls.html"), "<html><head><title>hls</title></head><body><video><source src=\"ts.m3u8\" type=\"application/x-mpegURL\"></video></body></html>").unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn same_result_with_and_without_ffmpeg() {
    if ["ffmpeg", "ffprobe", "yt-dlp"].iter().any(|t| found(t).is_none()) {
        eprintln!("skip: ffmpeg/yt-dlp not installed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let www = tmp.path().join("www");
    std::fs::create_dir_all(&www).unwrap();
    fixtures(&www);
    let root = www.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let p = root.join(uri.path().trim_start_matches('/'));
        async move {
            let ct = match p.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("mpd") => "application/dash+xml",
                Some("m3u8") => "application/x-mpegURL",
                _ => "application/octet-stream",
            };
            match tokio::fs::read(&p).await {
                Ok(d) => (axum::http::StatusCode::OK, [("content-type", ct)], d),
                Err(_) => (axum::http::StatusCode::NOT_FOUND, [("content-type", "text/plain")], vec![]),
            }
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });

    let mut out: Vec<Vec<(String, Vec<f64>)>> = vec![];
    for own in [false, true] {
        let paths = Paths::portable(&tmp.path().join(format!("home-{own}")));
        paths.ensure().unwrap();
        // 下完以后不往文件里写标题、封面：那一步用 FFmpeg，会把文件重新装一遍，看不出是谁装的
        Settings { pick_seconds: 1, language: "zh-CN".into(), proxy_mode: "none".into(), auto_update: false, embed_info: false, own_mux: own, save_dir: tmp.path().join(format!("out-{own}")).display().to_string(), ..Default::default() }.save(&paths.settings()).unwrap();
        let core = Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let mut got = vec![];
        for page in ["ts.m3u8", "ac3.m3u8", "dash.html", "hls.html"] {
            let id = core.add(AddRequest { url: format!("{base}/{page}"), ..Default::default() }).unwrap().id;
            let j = tokio::time::timeout(Duration::from_secs(60), core.wait(id)).await.expect("一分钟内下完").unwrap();
            assert_eq!(j.state, JobState::Done, "{page} {:?} {:?}", j.err, j.log);
            let p = j.path.clone().unwrap();
            decodes(&p);
            // 谁装的看文件里的记号：FFmpeg 会写上 Lavf
            let lavf = std::fs::read(&p).unwrap().windows(4).any(|w| w == b"Lavf");
            assert_eq!(lavf, !own || page == "ac3.m3u8", "{page} own={own}：{:?}", j.log);
            assert_eq!(j.log.iter().any(|l| l.1.contains("改用 FFmpeg")), own && page == "ac3.m3u8", "{page} {:?}", j.log);
            got.push(inside(&p));
        }
        out.push(got);
    }
    for (a, b) in out[0].iter().zip(&out[1]) {
        assert_eq!(a.0, b.0, "FFmpeg 装的和自己装的，里面的画面和声音要一样");
        // 画面和声音错开多少（音画对不对得齐）；edit list 按毫秒记，差 2 毫秒以内
        assert!(a.1.len() == 2 && b.1.len() == 2 && ((a.1[0] - a.1[1]) - (b.1[0] - b.1[1])).abs() < 0.002, "{:?} {:?}", a.1, b.1);
    }
}
