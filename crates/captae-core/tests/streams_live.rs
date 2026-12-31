//! 「选清晰度和格式」拿真视频试一遍：读出每一路，每种格式和编码挑一路下完，用 ffprobe 看拿到的是不是那一路、有没有声音；
//! 再试一次「WebM · 最清晰」（原来会配上 WebM 装不下的 AAC）。要联网，平时跳过，手动跑：
//!   CAPTAE_LIVE_STREAMS=<链接> [CAPTAE_LIVE_MAX=720] [CAPTAE_LIVE_SIDECARS=<附带工具的目录>] cargo test -p captae-core --test streams_live -- --ignored --nocapture
//! 只写临时目录，跑完删掉。

use captae_core::*;
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore]
async fn every_kind_of_stream() {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let Some(url) = env("CAPTAE_LIVE_STREAMS") else {
        eprintln!("没设 CAPTAE_LIVE_STREAMS，跳过");
        return;
    };
    let max: u32 = env("CAPTAE_LIVE_MAX").and_then(|v| v.parse().ok()).unwrap_or(720);
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::portable(dir.path());
    paths.ensure().unwrap();
    let core = Core::open(Options { paths, sidecar_dir: env("CAPTAE_LIVE_SIDECARS").map(Into::into), restore: false }).await.unwrap();
    core.patch_settings(&serde_json::json!({"autoUpdate": false})).unwrap();

    let info = ops::tasks::probe_link(&core, &url).await.unwrap();
    println!("{:?}", info.title);
    for s in &info.streams {
        println!("{:>5} {:>8} {:>5} {:>6} {:>6} kbps {:>12} 字节 hdr={} premium={}", s.id, s.label, s.fmt, s.codec, s.kbps.unwrap_or(0), s.bytes.unwrap_or(0), s.hdr, s.premium);
    }
    // 每种（格式，编码）挑不超过 max 的最高一路
    let mut picks: Vec<&probe::Stream> = vec![];
    for s in info.streams.iter().filter(|s| s.height <= max) {
        if !picks.iter().any(|p| (&p.fmt, &p.codec) == (&s.fmt, &s.codec)) {
            picks.push(s);
        }
    }
    assert!(!picks.is_empty(), "没有不超过 {max}p 的");
    let get = |req: AddRequest| {
        let core = core.clone();
        async move {
            let j = core.add(req).unwrap();
            let j = tokio::time::timeout(Duration::from_secs(300), core.wait(j.id)).await.expect("5 分钟内下完").unwrap();
            assert_eq!(j.state, JobState::Done, "{:?} {:?}", j.err, j.log);
            let path = j.path.clone().expect("有成品");
            let m = ffmpeg::probe(&core.toolbox(), &path).await.unwrap();
            let (codec, audio) = (m.vcodec.expect("有画面"), m.acodec.expect("有声音"));
            let side = m.width.unwrap().min(m.height.unwrap());
            let size = std::fs::metadata(&path).unwrap().len();
            if let Some(l) = j.log.iter().find(|l| l.2 == "warn") {
                println!("  提醒：{}", l.1);
            }
            println!("  → {} {}p {} + {} {size} 字节", path.extension().unwrap().to_string_lossy(), side, codec, audio);
            (path.extension().unwrap().to_string_lossy().to_lowercase(), side, m.fps.unwrap_or(0.0).round() as u32, codec, audio, size)
        }
    };
    for s in picks {
        println!("{} {} {} {}", s.id, s.label, s.fmt, s.codec);
        let (ext, side, fps, codec, _, size) = get(AddRequest { url: url.clone(), quality: Some(format!("{}p", s.height)), format: Some(s.fmt.clone()), stream: Some(s.id.clone()), ..Default::default() }).await;
        let want = match s.codec.as_str() {
            "H.264" => "h264",
            "H.265" => "hevc",
            "AV1" => "av1",
            "VP9" => "vp9",
            _ => codec.as_str(),
        };
        assert_eq!((ext.as_str(), side, codec.as_str()), (s.fmt.to_lowercase().as_str(), s.height, want));
        assert_eq!(s.label, if fps > 30 { format!("{side}p{fps}") } else { format!("{side}p") });
        if let Some(b) = s.bytes {
            assert!((size as f64 / b as f64 - 1.0).abs() < 0.15, "列表里写 {b}，实际 {size}");
        }
    }
    println!("WebM · 最高到 {max}p");
    let (ext, _, _, _, audio, _) = get(AddRequest { url: url.clone(), quality: Some(format!("{max}p")), format: Some("WebM".into()), ..Default::default() }).await;
    assert_eq!((ext.as_str(), audio.as_str()), ("webm", "opus"));
}
