//! 整条任务的测试。
//!
//! 不联网的几条：准备好的结果（认歌、歌词）直接放进缓存，用假的 MusicHost（`host::fake`），测准备文件、挪歌词、剪前后、写标签、写 TTML、加进去、没被允许时的退路、出错不留半成品。
//! 联网的一条（`live_*`，设 CAPTAE_TEST_NET=1 才跑，维护者本机才有测试歌曲和 S1 的认歌小程序）：用真的 Shazam（S1 的 ShazamSpike）、真的 iTunes、AMLL、LRCLIB、MusicBrainz 跑完整的准备和加入，
//! 加入的那一步换成复制到测试目录。做出来的文件放在 `work/apple-music/m1/live/`，再拿到虚拟机里的「音乐」核对（见 work/apple-music/m1/）。

use super::host::fake::Fake;
use super::host::{Added, MusicHost, Perm, ShazamHit};
use super::lyrics::{ttml, Line, Lyrics, Source, Syl, Timing};
use super::offset::{Group, Mapping};
use super::*;
use crate::library::NewAsset;
use crate::{Options, Paths};
use futures_util::future::BoxFuture;
use std::sync::Arc;

async fn core(dir: &Path) -> Core {
    let paths = Paths::portable(dir);
    paths.ensure().unwrap();
    std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
}

fn ff(args: &[&str], out: &Path) -> bool {
    super::media::tests::make(args, out)
}

/// 一首「MV」：前面多 5 秒、后面多 5 秒，原曲 30 秒（这里用正弦波顶替）
fn song_file(dir: &Path, video: bool) -> Option<PathBuf> {
    let p = dir.join(if video { "mv.mp4" } else { "mv.m4a" });
    let ok = if video {
        ff(&["-f", "lavfi", "-i", "testsrc=d=40:size=320x240:r=25", "-f", "lavfi", "-i", "sine=f=440:d=40", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"], &p)
    } else {
        ff(&["-f", "lavfi", "-i", "sine=f=440:d=40", "-c:a", "aac"], &p)
    };
    ok.then_some(p)
}

/// 原曲时间的逐字歌词：第 10 秒、第 20 秒各一行
fn amll_lyrics() -> Lyrics {
    let l = |s: f64, a: &str, b: &str| Line {
        start: Some(s),
        end: Some(s + 2.0),
        text: format!("{a}{b}"),
        syls: vec![Syl { start: s, end: s + 1.0, text: a.into() }, Syl { start: s + 1.0, end: s + 2.0, text: b.into() }],
        ..Default::default()
    };
    let mut ly = Lyrics { lines: vec![l(10.0, "故", "事"), l(20.0, "的", "花")], source: Source::Amll, author: Some("tester".into()), ..Default::default() };
    ly.recompute_timing();
    ly
}

fn prepared(by: By, shift: Option<f64>, has_video: bool, cover: Option<&Path>) -> Prepared {
    Prepared {
        at: crate::util::now_ms(),
        id: Identified {
            by,
            meta: MusicMeta { title: "晴天".into(), artist: "周杰伦".into(), album: "叶惠美".into(), album_artist: "周杰伦".into(), year: "2003".into(), track: Some([3, 11]), isrc: Some("TWK970300503".into()), ..Default::default() },
            covers: cover.map(|c| vec![Cover { kind: "frame".into(), src: c.display().to_string() }]).unwrap_or_default(),
            song_dur: Some(30.0),
            mapping: shift.map(|s| Mapping { groups: vec![Group { shift: s, from: 0.0, to: f64::INFINITY }] }),
            alt_titles: vec![],
            shaky: false,
        },
        audio_dur: Some(40.0),
        has_video,
        lyrics: Some(amll_lyrics()),
        subs: vec![],
        degraded: false,
    }
}

/// 放一条素材进素材库，把「准备」的结果放进缓存
fn put(core: &Core, file: &Path, p: &Prepared) -> i64 {
    let id = core.lib.add(&NewAsset { kind: if p.has_video { "video" } else { "audio" }.into(), title: "周杰伦 - 晴天".into(), path: file.to_path_buf(), format: "MP4".into(), size: 1, page_url: "https://example.com/v".into(), ..Default::default() }).unwrap();
    core.lib.cache_set(id, "music_meta", &serde_json::to_string(p).unwrap()).unwrap();
    id
}

async fn run(core: &Core, host: Arc<dyn MusicHost>, id: i64, opts: MusicAddOpts) -> Result<MusicDone> {
    let c = core.clone();
    let v = core.run_task("music", "t".into(), Some(id), |rep| async move { Ok(serde_json::json!(add(&c, &host, id, opts, &rep).await?)) }).await?;
    Ok(serde_json::from_value(v)?)
}

fn tags(p: &Path) -> serde_json::Value {
    let out = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format=duration:format_tags", "-of", "json"]).arg(p).output().unwrap();
    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["format"].clone()
}

#[tokio::test]
async fn adds_audio_with_trim_lyrics_and_tags() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let cover = d.path().join("thumb.png");
    assert!(ff(&["-f", "lavfi", "-i", "testsrc=size=640x360", "-frames:v", "1"], &cover));
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), false, Some(&cover)));
    let media = d.path().join("Music Media");
    let fake = Arc::new(Fake { media_dir: Some(media.clone()), ..Default::default() });
    let done = run(&core, fake.clone(), id, MusicAddOpts::default()).await.unwrap();

    // 剪掉了前后：歌在这段音频里是 5..35 秒，前后各留 0.5 秒
    assert_eq!(done.trimmed, Some([4.5, 35.5]));
    assert_eq!(done.persistent_id.as_deref(), Some("A264200500E7F418"));
    assert!(!done.via_folder);
    assert_eq!(done.lyrics_timing, Timing::Syllable);
    let added = fake.added.lock().unwrap().clone();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].1, "Captae");
    assert!(!added[0].2);
    // 「音乐」复制了一份：我们那份删掉了，结果里是它那份
    assert!(!added[0].0.exists(), "我们那份要删掉");
    let path = done.path.clone().unwrap();
    assert!(path.starts_with(&media), "{path:?}");
    let f = tags(&path);
    assert!((f["duration"].as_str().unwrap().parse::<f64>().unwrap() - 31.0).abs() < 0.3, "{f}");
    assert_eq!(f["tags"]["title"], "晴天");
    assert_eq!(f["tags"]["artist"], "周杰伦");
    assert_eq!(f["tags"]["album"], "叶惠美");
    assert_eq!(f["tags"]["track"], "3/11");
    assert_eq!(f["tags"]["lyrics"], "故事\n\n的花", "纯文本，隔了 6 秒以上另起一段");
    assert_eq!(f["tags"]["comment"], "https://example.com/v");
    assert_eq!(f["tags"]["media_type"], "1");
    // TTML 在素材旁边：原曲第 10 秒 → 这段音频第 15 秒 → 剪掉前面 4.5 秒以后是第 10.5 秒
    let t = done.ttml.clone().unwrap();
    assert_eq!(t, src.with_extension("ttml"));
    let x = std::fs::read_to_string(&t).unwrap();
    assert!(x.contains(ttml::MARK) && x.contains("ttmlAuthorGithubLogin\" value=\"tester\""));
    let back = ttml::parse(&x, Source::Amll).unwrap();
    assert!((back.lines[0].start.unwrap() - 10.5).abs() < 0.001, "{:?}", back.lines[0]);
    assert!((back.lines[1].syls[1].start - 21.5).abs() < 0.001);
    // 记下了
    let rec = super::added(&core, Some(&(fake.clone() as Arc<dyn MusicHost>)), id).await.unwrap();
    assert_eq!(rec.persistent_id.as_deref(), Some("A264200500E7F418"));
    assert_eq!(rec.timing, Timing::Syllable);
    // 中间文件都删了
    let left: Vec<_> = std::fs::read_dir(&core.paths.work).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.iter().all(|n| !n.to_string_lossy().starts_with("music-")), "{left:?}");

    // 再加一次（歌名一样）：文件名加序号，不覆盖
    let fake2 = Arc::new(Fake { media_dir: None, ..Default::default() });
    let done2 = run(&core, fake2.clone(), id, MusicAddOpts { trim: false, lyrics: LyricsChoice { use_: "text".into(), ..Default::default() }, ..Default::default() }).await.unwrap();
    // 「音乐」直接用我们这份（没复制）：留着
    let p2 = done2.path.clone().unwrap();
    assert!(p2.exists() && p2.parent().unwrap().ends_with("Apple Music"), "{p2:?}");
    assert_eq!(done2.trimmed, None);
    assert_eq!(done2.lyrics_timing, Timing::Text);
    assert!(done2.ttml.is_none(), "只有文字不写 TTML");
    assert!((tags(&p2)["duration"].as_str().unwrap().parse::<f64>().unwrap() - 40.0).abs() < 0.3);

    // 「音乐」加进去了、但没说文件在哪：我们这份留着（可能它就是直接用这份）
    let fake3 = Arc::new(Fake { media_dir: Some(d.path().join("other")), no_location: true, ..Default::default() });
    let done3 = run(&core, fake3, id, MusicAddOpts { trim: false, ..Default::default() }).await.unwrap();
    assert!(done3.path.as_ref().unwrap().exists(), "{:?}", done3.path);
}

#[tokio::test]
async fn video_folder_fallback_and_failures() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), true) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), true, None));
    // 没被允许控制「音乐」：放进「自动添加到音乐」文件夹
    let auto = d.path().join("Automatically Add to Music.localized");
    std::fs::create_dir_all(&auto).unwrap();
    let fake = Arc::new(Fake { auto_dir: Some(auto.clone()), ..Default::default() });
    *fake.perm.lock().unwrap() = Some(Perm::No);
    let done = run(&core, fake.clone(), id, MusicAddOpts { form: "video".into(), lyrics: LyricsChoice { use_: "none".into(), ..Default::default() }, ..Default::default() }).await.unwrap();
    assert!(done.via_folder);
    assert_eq!(done.persistent_id, None);
    assert_eq!(done.trimmed, None, "音乐视频不剪");
    let p = done.path.clone().unwrap();
    assert!(p.starts_with(&auto) && p.extension().unwrap() == "m4v", "{p:?}");
    assert_eq!(tags(&p)["tags"]["media_type"], "6");
    assert!(tags(&p)["tags"]["lyrics"].is_null());
    let out_dir = core.paths.music.join("Apple Music");
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0, "挪走了，原处不留");

    // 「音乐」报别的错：任务失败，半成品删掉
    let bad = Arc::new(Fake { fail_add: Some("Music got an error".into()), ..Default::default() });
    let e = run(&core, bad, id, MusicAddOpts::default()).await.unwrap_err();
    assert!(format!("{e:#}").contains("Music got an error"), "{e:#}");
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0, "不留半成品");

    // 只有声音的素材不能加成音乐视频；歌名不能是空的
    std::fs::create_dir_all(d.path().join("a")).unwrap();
    let a = song_file(&d.path().join("a"), false).unwrap();
    let aid = put(&core, &a, &prepared(By::Shazam, Some(5.0), false, None));
    let ok = Arc::new(Fake::default());
    assert!(run(&core, ok.clone(), aid, MusicAddOpts { form: "video".into(), ..Default::default() }).await.is_err());
    let empty = MusicMeta { title: " ".into(), ..Default::default() };
    assert!(run(&core, ok, aid, MusicAddOpts { meta: Some(empty), ..Default::default() }).await.is_err());
}

#[tokio::test]
async fn degraded_prepare_is_kept_briefly() {
    // 存了多久还能用：一般一天，找歌词出错过的 10 分钟
    assert!(still_fresh(false, 11 * 60 * 1000) && still_fresh(false, 23 * 3600 * 1000) && !still_fresh(false, 25 * 3600 * 1000));
    assert!(still_fresh(true, 9 * 60 * 1000) && !still_fresh(true, 11 * 60 * 1000));
    // 刚存的（出错过也一样）：直接用，不会去读那个不是音频的文件
    let d = tempfile::tempdir().unwrap();
    let core = core(&d.path().join("home")).await;
    let mut p = prepared(By::Shazam, Some(5.0), false, None);
    p.degraded = true;
    p.id.meta.title = "存下的".into();
    let file = d.path().join("x.m4a");
    std::fs::write(&file, b"x").unwrap();
    let id = put(&core, &file, &p);
    assert_eq!(prepare(&core, None, id, false).await.unwrap().id.meta.title, "存下的");
    // 旧版存的（没有 degraded 这一项）照样读得出
    let mut v = serde_json::to_value(&p).unwrap();
    v.as_object_mut().unwrap().remove("degraded");
    core.lib.cache_set(id, "music_meta", &v.to_string()).unwrap();
    assert!(!prepare(&core, None, id, false).await.unwrap().degraded);
}

/// （M2）第一次加入：系统窗口在问权限时，任务带 `wait: "perm"`，加进去以后清掉；之前先让「音乐」在后台打开（不然查不出权限）
#[tokio::test]
async fn marks_task_waiting_for_permission() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), false, None));
    let mut rx = core.subscribe();
    let fake = Arc::new(Fake::default());
    *fake.perm.lock().unwrap() = Some(Perm::Ask);
    run(&core, fake.clone(), id, MusicAddOpts { lyrics: LyricsChoice { use_: "none".into(), ..Default::default() }, ..Default::default() }).await.unwrap();
    let mut waits = vec![];
    while let Ok(ev) = rx.try_recv() {
        if let crate::Event::Task { task } = ev {
            waits.push((task.step, task.wait.clone(), task.st));
        }
    }
    let i = waits.iter().position(|w| w.1.as_deref() == Some("perm")).unwrap_or_else(|| panic!("没标上在等权限：{waits:?}"));
    assert_eq!(waits[i].0, Some((3, 3)), "在「加进『音乐』」这一步等：{waits:?}");
    assert!(waits[..i].iter().all(|w| w.1.is_none()), "之前不标：{waits:?}");
    let last = waits.last().unwrap();
    assert_eq!((last.1.as_deref(), last.2), (None, "ok"), "加完清掉：{waits:?}");
    assert_eq!(*fake.launched.lock().unwrap(), 1, "查权限之前先在后台打开「音乐」");
    // 等着的时候出错：最后的状态里不留 wait，报错里带着原因（任务的报错只取最外面一层，原因要写进那一句）
    let mut rx = core.subscribe();
    let bad = Arc::new(Fake { fail_add: Some("「音乐」没有回应".into()), ..Default::default() });
    *bad.perm.lock().unwrap() = Some(Perm::Ask);
    run(&core, bad, id, MusicAddOpts { lyrics: LyricsChoice { use_: "none".into(), ..Default::default() }, ..Default::default() }).await.unwrap_err();
    let mut last = None;
    let mut waited = false;
    while let Ok(ev) = rx.try_recv() {
        if let crate::Event::Task { task } = ev {
            waited |= task.wait.as_deref() == Some("perm");
            last = Some(task);
        }
    }
    let last = last.unwrap();
    assert!(waited);
    assert_eq!((last.st, last.wait.as_deref()), ("err", None));
    assert_eq!(last.err.as_deref(), Some("没加进「音乐」：「音乐」没有回应"));
    // 已经允许过：不标
    let mut rx = core.subscribe();
    let yes = Arc::new(Fake::default());
    run(&core, yes, id, MusicAddOpts { lyrics: LyricsChoice { use_: "none".into(), ..Default::default() }, ..Default::default() }).await.unwrap();
    while let Ok(ev) = rx.try_recv() {
        if let crate::Event::Task { task } = ev {
            assert!(task.wait.is_none(), "{task:?}");
        }
    }
}

#[test]
fn fit_and_trim_rules() {
    // Shazam 认出来、整份平移
    let p = prepared(By::Shazam, Some(5.0), false, None);
    let (l, bad) = fit(&p);
    assert!(!bad && l.as_ref().unwrap().lines[0].start == Some(15.0));
    assert_eq!(trim_of(&p), Some(TrimInfo { start: 4.5, end: 35.5, head: 4.5, tail: 4.5 }));
    // 按标题找到的：外面的时间没法核对，去掉
    let p = prepared(By::Title, None, false, None);
    let (l, bad) = fit(&p);
    assert!(bad && l.as_ref().unwrap().timing == Timing::Text);
    assert_eq!(trim_of(&p), None);
    // 中间剪过：第二行落在不确定的地方 → 整份只当文字
    let mut p = prepared(By::Shazam, None, false, None);
    p.id.mapping = Some(Mapping { groups: vec![Group { shift: 1.0, from: 0.0, to: 15.0 }, Group { shift: 20.0, from: 25.0, to: f64::INFINITY }] });
    let (l, bad) = fit(&p);
    assert!(bad && l.unwrap().timing == Timing::Text);
    // 中间剪过、每行都落在确定的地方：各挪各的
    p.id.mapping = Some(Mapping { groups: vec![Group { shift: 1.0, from: 0.0, to: 15.0 }, Group { shift: 20.0, from: 15.0, to: f64::INFINITY }] });
    let (l, bad) = fit(&p);
    let l = l.unwrap();
    assert!(!bad && l.lines[0].start == Some(11.0) && l.lines[1].start == Some(40.0));
    // 多出来不到 1 秒不剪
    let mut p = prepared(By::Shazam, Some(1.2), false, None);
    p.audio_dur = Some(31.5);
    assert_eq!(trim_of(&p), None);
}

#[tokio::test]
async fn subs_and_pasted_lyrics() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), false, None));
    let fake = Arc::new(Fake::default());
    // 粘贴的歌词：只放文字；选了在本机对、现在还对不了 → 只放文字并说明
    let done = run(&core, fake.clone(), id, MusicAddOpts { lyrics: LyricsChoice { use_: "align".into(), text: Some("第一行\n第二行".into()), ..Default::default() }, ..Default::default() }).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Text);
    assert_eq!(done.lyrics_source, Some(Source::User));
    assert!(done.note.is_some());
    assert_eq!(tags(done.path.as_ref().unwrap())["tags"]["lyrics"], "第一行\n第二行");
    // 要用视频字幕、视频又没有
    assert!(run(&core, fake, id, MusicAddOpts { lyrics: LyricsChoice { use_: "subs".into(), ..Default::default() }, ..Default::default() }).await.is_err());
}

// ---------------------------------------------------------------- 联网，真的认歌

/// 用 S1 的认歌小程序（Developer ID 签名、开通了 ShazamKit 的 app.captae.dev）认歌；加进去换成复制到 `media`
struct LiveHost {
    spike: PathBuf,
    media: PathBuf,
}

impl MusicHost for LiveHost {
    fn shazam(&self, wav: PathBuf) -> BoxFuture<'static, Result<Option<ShazamHit>>> {
        let spike = self.spike.clone();
        Box::pin(async move {
            let out = wav.with_extension("jsonl");
            let st = tokio::process::Command::new(&spike).arg(&out).arg("pcm").arg("live").arg(format!("{}@0", wav.display())).output().await?;
            if !st.status.success() {
                bail!("认歌小程序没跑成");
            }
            let line = std::fs::read_to_string(&out)?;
            let v: serde_json::Value = serde_json::from_str(line.lines().last().unwrap_or("{}"))?;
            if let Some(e) = v["error"].as_str() {
                bail!("{e}");
            }
            if v["matched"] != true {
                return Ok(None);
            }
            let s = |k: &str| v[k].as_str().map(str::to_string);
            Ok(Some(ShazamHit {
                title: s("title").unwrap_or_default(),
                artist: s("artist").unwrap_or_default(),
                apple_music_id: s("appleMusicID"),
                isrc: s("isrc"),
                artwork_url: s("artworkURL"),
                genres: v["genres"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                explicit: v["explicit"] == true,
                match_offset: v["matchOffset"].as_f64().unwrap_or(0.0),
            }))
        })
    }
    fn permission(&self) -> BoxFuture<'static, Perm> {
        Box::pin(async { Perm::Yes })
    }
    fn add(&self, file: PathBuf, _: String, video: bool) -> BoxFuture<'static, Result<Added>> {
        let to = self.media.join(file.file_name().unwrap());
        Box::pin(async move {
            std::fs::copy(&file, &to)?;
            Ok(Added { persistent_id: "LIVE".into(), location: Some(to), media_kind: if video { "music video".into() } else { "song".into() } })
        })
    }
    fn auto_add_dir(&self) -> Option<PathBuf> {
        None
    }
    fn exists(&self, _: String) -> BoxFuture<'static, Result<bool>> {
        Box::pin(async { Ok(true) })
    }
    fn reveal(&self, _: String) -> BoxFuture<'static, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn open_privacy(&self) -> Result<()> {
        Ok(())
    }
}

/// 测试歌曲（work/apple-music/songs）里挑几首 MV 走完整的准备和加入。结果写进 work/apple-music/m1/live/result.json
#[tokio::test]
async fn live_prepare_and_add_real_songs() {
    if std::env::var("CAPTAE_TEST_NET").is_err() {
        return eprintln!("skip: 设 CAPTAE_TEST_NET=1 才联网");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music");
    let spike = root.join("spikes/s1/bin/ShazamDev.app/Contents/MacOS/ShazamSpike");
    let songs = root.join("songs");
    if !spike.exists() || !songs.join("manifest.json").exists() {
        return eprintln!("skip: 没有 S1 的认歌小程序或测试歌曲");
    }
    let manifest: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(songs.join("manifest.json")).unwrap()).unwrap();
    let out = root.join("m1/live");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(out.join("media")).unwrap();
    let home = out.join("home");
    let core = core(&home).await;
    let host: Arc<dyn MusicHost> = Arc::new(LiveHost { spike, media: out.join("media") });
    // 光年之外（MV 只差 0.06 秒）、后来的我们（前面多 1.42 秒）、晴天（前面多 14.36 秒、中间剪过）、Shivers（结尾剪过）、Lemon（日文）、Rolling In the Deep（英文）
    let pick = ["1190070744", "1158763996", "535824738", "1581087034", "1537460612", "403037877"];
    let mut results = vec![];
    for sid in pick {
        let Some(m) = manifest.iter().find(|m| m["id"] == sid) else { continue };
        let file = songs.join(sid).join("mv.mp4");
        if !file.exists() {
            continue;
        }
        let mv = &m["mv"];
        let aid = core.lib.add(&NewAsset { kind: "video".into(), title: mv["videoTitle"].as_str().unwrap_or("").into(), uploader: mv["uploader"].as_str().unwrap_or("").into(), path: file.clone(), format: "MP4".into(), size: 1, ..Default::default() }).unwrap();
        let t0 = std::time::Instant::now();
        let p = prepare(&core, Some(&host), aid, true).await.unwrap();
        let prep_s = t0.elapsed().as_secs_f64();
        let v = view(&core, Some(&host), aid, &p).await;
        let done = run(&core, host.clone(), aid, MusicAddOpts::default()).await;
        let r = serde_json::json!({
            "id": sid, "want": [m["title"], m["artist"]], "videoTitle": mv["videoTitle"], "prepareSeconds": prep_s,
            "by": v.identified_by, "meta": v.meta, "covers": v.covers.len(), "mapping": p.id.mapping, "songDur": p.id.song_dur, "audioDur": p.audio_dur,
            "lyrics": {"timing": v.lyrics.timing, "source": v.lyrics.source, "author": v.lyrics.author, "offsetBad": v.lyrics.offset_bad, "first": v.lyrics.lines.first()},
            "trim": v.trim, "mvOffsets": mv["offsets"],
            "done": done.as_ref().map(|d| serde_json::json!(d)).unwrap_or_else(|e| serde_json::json!({"error": format!("{e:#}")})),
        });
        eprintln!("{}", serde_json::to_string(&r).unwrap());
        results.push(r);
    }
    std::fs::write(out.join("result.json"), serde_json::to_string_pretty(&results).unwrap()).unwrap();
    assert!(!results.is_empty());
    for r in &results {
        assert!(r["done"]["error"].is_null(), "{r}");
    }
    // 认对了几首：认出的歌名和清单里的像
    let right = results.iter().filter(|r| sim(r["meta"]["title"].as_str().unwrap_or(""), r["want"][0].as_str().unwrap_or("")) >= 0.6).count();
    assert!(right * 10 >= results.len() * 8, "认对 {right}/{}", results.len());
}

// ---------------------------------------------------------------- M3：加入时在本机对时间（测试替身喂现成的识别结果，不跑模型）

use super::align::testkit as atk;

/// 当作装了语音识别：`words` 是这段音频（剪过前后的话是剪过以后的）的「识别结果」。没有 python3 时回 false（跳过）
fn fake_asr(core: &Core, words: Vec<serde_json::Value>) -> bool {
    let Some(p) = atk::python() else {
        eprintln!("跳过：没有 python3（3.9 起）");
        return false;
    };
    atk::set(core, Some(atk::Fake { python: p, words }));
    true
}

fn read_ttml(p: &Path) -> Lyrics {
    ttml::parse(&std::fs::read_to_string(p).unwrap(), Source::Amll).unwrap()
}

fn syl_line(s: f64, a: &str, b: &str) -> Line {
    Line { start: Some(s), end: Some(s + 2.0), text: format!("{a}{b}"), syls: vec![Syl { start: s, end: s + 1.0, text: a.into() }, Syl { start: s + 1.0, end: s + 2.0, text: b.into() }], ..Default::default() }
}

#[tokio::test]
async fn add_aligns_text_only_and_line_lyrics() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    // 剪掉前面 4.5 秒以后：「故事」在 10.5 秒、「的花」在 20.5 秒
    let mut words = atk::words_for("故事", 10.5, 0.5);
    words.extend(atk::words_for("的花", 20.5, 0.5));
    if !fake_asr(&core, words) {
        return;
    }
    // 只有文字（LRCLIB 的 plainLyrics）、「有时间就用，只有文字时能对就对」：在本机对
    let mut p = prepared(By::Shazam, Some(5.0), false, None);
    p.lyrics.as_mut().unwrap().drop_times();
    let id = put(&core, &src, &p);
    let done = run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.trimmed, Some([4.5, 35.5]));
    assert_eq!(done.lyrics_timing, Timing::Syllable);
    assert!(done.note.is_none());
    let back = read_ttml(done.ttml.as_ref().unwrap());
    assert!((back.lines[0].syls[0].start - 10.5).abs() < 0.01 && (back.lines[1].syls[1].start - 21.0).abs() < 0.01, "{:?}", back.lines);
    let rep = atk::last(&core).unwrap();
    assert_eq!((rep.word_lines, rep.line_only), (2, 0));
    assert_eq!(tags(done.path.as_ref().unwrap())["tags"]["lyrics"], "故事\n\n的花", "©lyr 照样只写纯文本");

    // 逐行时间（LRCLIB 的 syncedLyrics）、选了「在本机对到每个字」：拿挪好的逐行时间当窗口
    let mut p = prepared(By::Shazam, Some(5.0), false, None);
    for l in &mut p.lyrics.as_mut().unwrap().lines {
        l.syls.clear();
        l.end = None;
    }
    p.lyrics.as_mut().unwrap().recompute_timing();
    assert_eq!(p.lyrics.as_ref().unwrap().timing, Timing::Line);
    std::fs::create_dir_all(d.path().join("b")).unwrap();
    let src2 = song_file(&d.path().join("b"), false).unwrap();
    let id2 = put(&core, &src2, &p);
    let opts = MusicAddOpts { lyrics: LyricsChoice { use_: "align".into(), ..Default::default() }, ..Default::default() };
    let done = run(&core, Arc::new(Fake::default()), id2, opts).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Syllable);
    let back = read_ttml(done.ttml.as_ref().unwrap());
    assert!((back.lines[0].syls[1].start - 11.0).abs() < 0.01, "{:?}", back.lines[0]);
    assert_eq!(atk::last(&core).unwrap().word_lines, 2);
    // 逐行时间、选「有时间就用」：不对
    let done = run(&core, Arc::new(Fake::default()), id2, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Line);
    assert!(atk::last(&core).is_none(), "没在本机对");
}

#[tokio::test]
async fn add_aligns_only_uncertain_lines_of_a_cut_mv() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    // 中间剪过（晴天的 MV 那样）：原曲 0–15 秒往后挪 1 秒，25 秒以后挪 20 秒，中间不确定。第二行（原曲 20 秒）落在不确定的地方
    let mut p = prepared(By::Shazam, None, false, None);
    p.id.mapping = Some(Mapping { groups: vec![Group { shift: 1.0, from: 0.0, to: 15.0 }, Group { shift: 20.0, from: 25.0, to: f64::INFINITY }] });
    let id = put(&core, &src, &p);
    let mut words = atk::words_for("故事", 11.3, 0.5);
    words.extend(atk::words_for("的花", 39.6, 0.5));
    if !fake_asr(&core, words) {
        return;
    }
    let done = run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.trimmed, None);
    assert_eq!(done.lyrics_timing, Timing::Syllable);
    let back = read_ttml(done.ttml.as_ref().unwrap());
    // 第一行照 AMLL 的时间挪 1 秒（不用本机识别的 11.3）；第二行在本机对
    assert_eq!((back.lines[0].syls[0].start, back.lines[0].syls[1].start), (11.0, 12.0));
    assert!((back.lines[1].syls[0].start - 39.6).abs() < 0.01 && (back.lines[1].syls[1].start - 40.1).abs() < 0.01, "{:?}", back.lines[1]);
    let rep = atk::last(&core).unwrap();
    assert_eq!((rep.word_lines, rep.line_only), (1, 0), "只对了一行");

    // 没装语音识别：整份只当文字（不出一半对一半错的歌词）
    atk::set(&core, None);
    let done = run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Text);
    assert!(done.ttml.is_none() && done.note.is_none());
}

#[tokio::test]
async fn add_verifies_lyrics_found_by_title() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    // 按标题找到的（没有 Shazam 的时间对应）：AMLL 的逐音节时间是原曲的，这段音频整份晚 3 秒
    let mut p = prepared(By::Title, None, false, None);
    let mut ly = Lyrics { lines: vec![syl_line(10.0, "故", "事"), syl_line(15.0, "的", "花"), syl_line(20.0, "从", "出"), syl_line(25.0, "生", "那")], source: Source::Amll, ..Default::default() };
    ly.recompute_timing();
    p.lyrics = Some(ly);
    let id = put(&core, &src, &p);
    // 没装语音识别：外面的时间没法核对，只当文字（和 M1 一样）
    let done = run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Text);
    let mut words = vec![];
    for (t, s) in [("故事", 13.0), ("的花", 18.0), ("从出", 23.0), ("生那", 28.0)] {
        words.extend(atk::words_for(t, s, 0.6));
    }
    if !fake_asr(&core, words) {
        return;
    }
    let done = run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!(done.lyrics_timing, Timing::Syllable);
    let back = read_ttml(done.ttml.as_ref().unwrap());
    // 核对上了：用 AMLL 人校的时间整份挪 3 秒（第二个字是 AMLL 的 +1 秒，不是识别的 +0.6 秒）
    for (l, s) in back.lines.iter().zip([10.0, 15.0, 20.0, 25.0]) {
        assert!((l.syls[0].start - (s + 3.0)).abs() < 1e-3 && (l.syls[1].start - (s + 4.0)).abs() < 1e-3, "{l:?}");
    }
    let rep = atk::last(&core).unwrap();
    assert_eq!(rep.verified, Some([4, 0]));
}

// ---------------------------------------------------------------- M3 端到端（维护者本机，设 CAPTAE_TEST_ALIGN_E2E 才跑）
//
// CAPTAE_TEST_ALIGN_E2E=<测试数据目录>（和 CAPTAE_HOME 一样的布局）。用 Captae 自己的安装入口（`ops::app::install_whisper`、
// `ops::music::pack_install`，就是桌面端那两个 Tauri 命令调的）从零装组件，再拿 work/apple-music/songs 的歌跑完整的 `music::add`
// （加入那一步换成假的「音乐」：复制到测试目录）。用例由 work/apple-music/m3/e2e_prep.py 写，结果由 e2e_eval.py 和 AMLL 比。
//   装：CAPTAE_TEST_ALIGN_STEP=whisper|align|remove cargo test -p captae-core --lib music::tests::e2e_install_components -- --nocapture
//   加：CAPTAE_TEST_ALIGN_LABEL=<这一轮叫什么> cargo test -p captae-core --lib music::tests::e2e_add_songs -- --nocapture

fn e2e_home(test: &str) -> Option<PathBuf> {
    let h = std::env::var_os("CAPTAE_TEST_ALIGN_E2E").map(PathBuf::from);
    if h.is_none() {
        eprintln!("跳过 {test}：设 CAPTAE_TEST_ALIGN_E2E=<测试数据目录> 才跑");
    }
    h
}

fn m3_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music/m3")
}

async fn e2e_core(home: &Path) -> Core {
    let paths = Paths::portable(home);
    paths.ensure().unwrap();
    if !paths.settings().exists() {
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    }
    Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
}

/// 数据目录里各样东西多大（字节）
fn e2e_sizes(data: &Path) -> serde_json::Value {
    let mut models = serde_json::Map::new();
    if let Ok(rd) = std::fs::read_dir(data.join("models")) {
        for e in rd.flatten() {
            models.insert(e.file_name().to_string_lossy().to_string(), serde_json::json!(align::dir_bytes(&e.path())));
        }
    }
    serde_json::json!({"venv": align::dir_bytes(&data.join("venv")), "venvAlign": align::dir_bytes(&data.join("venv-align")), "models": models})
}

#[tokio::test]
async fn e2e_install_components() {
    use std::io::Write;
    let Some(home) = e2e_home("e2e_install_components") else { return };
    let step = std::env::var("CAPTAE_TEST_ALIGN_STEP").unwrap_or_default();
    let core = e2e_core(&home).await;
    let data = core.paths.data.clone();
    let out = m3_dir().join("e2e");
    std::fs::create_dir_all(&out).unwrap();
    // 任务的进度事件：说明换了才记一行（界面上看到的就是这些）
    let mut rx = core.subscribe();
    let log = out.join(format!("install-{step}.jsonl"));
    let watcher = tokio::spawn(async move {
        let mut f = std::fs::File::create(&log).unwrap();
        let (t0, mut last) = (std::time::Instant::now(), String::new());
        loop {
            match rx.recv().await {
                Ok(crate::model::Event::Task { task }) => {
                    let key = format!("{}|{}|{}|{:?}", task.id, task.note.clone().unwrap_or_default(), task.st, task.err);
                    if key != last {
                        let _ = writeln!(f, "{}", serde_json::json!({"t": (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0, "id": task.id, "kind": task.kind, "pack": task.pack, "pct": task.pct, "st": task.st, "note": task.note, "eta": task.eta, "err": task.err}));
                        last = key;
                    }
                }
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
    });
    let before = e2e_sizes(&data);
    let t0 = std::time::Instant::now();
    let r = match step.as_str() {
        "whisper" => crate::ops::app::install_whisper(&core, Some("small".into())).await,
        "align" => crate::ops::music::pack_install(&core, "align").await,
        "remove" => crate::ops::music::pack_remove(&core, "align").await.map(|_| serde_json::json!({})),
        _ => panic!("CAPTAE_TEST_ALIGN_STEP 要是 whisper、align 或 remove"),
    };
    let secs = t0.elapsed().as_secs_f64();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    watcher.abort();
    let deps = crate::ops::app::deps_status(&core).await;
    let after = e2e_sizes(&data);
    let res = serde_json::json!({"step": step, "seconds": secs, "ok": r.is_ok(), "result": r.as_ref().ok(), "error": r.as_ref().err().map(|e| format!("{e:#}")),
        "before": before, "after": after, "deps": deps, "pack": align::pack_status(&core), "available": align::available(&core).await});
    eprintln!("{}", serde_json::to_string_pretty(&res).unwrap());
    std::fs::write(out.join(format!("install-{step}-result.json")), serde_json::to_string_pretty(&res).unwrap()).unwrap();
    r.unwrap();
    match step.as_str() {
        "whisper" => assert!(align::available(&core).await, "装完语音识别就能在本机对时间"),
        "align" => assert!(align::pack_status(&core).ok),
        _ => {
            // 删干净：环境和两个模型都不在了，语音识别的还在
            assert!(!data.join("venv-align").exists() && !align::pack_status(&core).ok);
            let left: Vec<String> = std::fs::read_dir(data.join("models")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            assert!(left.iter().all(|n| !n.contains("HTDemucs") && !n.contains("ForcedAligner")), "{left:?}");
            assert!(align::available(&core).await, "语音识别不受影响");
        }
    }
}

#[tokio::test]
async fn e2e_add_songs() {
    let Some(home) = e2e_home("e2e_add_songs") else { return };
    let label = std::env::var("CAPTAE_TEST_ALIGN_LABEL").expect("设 CAPTAE_TEST_ALIGN_LABEL（这一轮的名字，结果放 m3/e2e/<它>/）");
    // 只跑几条：CAPTAE_TEST_ALIGN_ONLY=text:1544722551,cut
    let only: Vec<String> = std::env::var("CAPTAE_TEST_ALIGN_ONLY").map(|s| s.split(',').map(str::to_string).collect()).unwrap_or_default();
    let cases: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(m3_dir().join("e2e/cases.json")).unwrap()).unwrap();
    let core = e2e_core(&home).await;
    assert!(align::available(&core).await, "要先装语音识别（CAPTAE_TEST_ALIGN_STEP=whisper）");
    let pack = align::pack_status(&core).ok;
    let out = m3_dir().join("e2e").join(&label);
    let media = out.join("media");
    let _ = std::fs::remove_dir_all(&media);
    std::fs::create_dir_all(&media).unwrap();
    let host: Arc<dyn MusicHost> = Arc::new(Fake { media_dir: Some(media.clone()), ..Default::default() });
    let mut results = vec![];
    for c in &cases {
        let (kind, id) = (c["kind"].as_str().unwrap(), c["id"].as_str().unwrap());
        if !only.is_empty() && !only.iter().any(|o| o == kind || o == &format!("{kind}:{id}")) {
            continue;
        }
        // 素材：音频复制一份放进这一轮的目录（TTML 写在素材旁边，不写进 songs/）
        let src = PathBuf::from(c["audio"].as_str().unwrap());
        let dir = out.join(kind);
        std::fs::create_dir_all(&dir).unwrap();
        let asset = dir.join(format!("{id}.{}", src.extension().unwrap().to_string_lossy()));
        let _ = std::fs::remove_file(asset.with_extension("ttml"));
        if !asset.exists() {
            std::fs::copy(&src, &asset).unwrap();
        }
        let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
        let lines: Vec<String> = serde_json::from_value(c["lines"].clone()).unwrap();
        let starts: Vec<f64> = serde_json::from_value(c["starts"].clone()).unwrap();
        let amll = || ttml::parse(&std::fs::read_to_string(c["amll"].as_str().unwrap()).unwrap(), Source::Amll).unwrap();
        let mv = kind == "cut" || kind == "verify";
        let song_dur = c["songDur"].as_f64().unwrap();
        let audio_dur = c["audioDur"].as_f64().unwrap();
        let (by, mapping, lyrics, opts) = match kind {
            "text" => (By::None, None, None, MusicAddOpts { lyrics: LyricsChoice { use_: "align".into(), text: Some(lines.join("\n")), ..Default::default() }, ..Default::default() }),
            "line" => {
                let mut l = Lyrics { lines: lines.iter().zip(&starts).map(|(t, s)| Line { start: Some(*s), text: t.clone(), ..Default::default() }).collect(), source: Source::Lrclib, ..Default::default() };
                l.recompute_timing();
                let m = Mapping { groups: vec![Group { shift: 0.0, from: 0.0, to: f64::INFINITY }] };
                (By::Shazam, Some(m), Some(l), MusicAddOpts { lyrics: LyricsChoice { use_: "align".into(), ..Default::default() }, ..Default::default() })
            }
            "cut" => {
                // Shazam 的时间对应：照 manifest 量的偏移（10% 到 90% 九处）画，M1 在这两首上用真的 Shazam 量出来的一样（晴天 14.34 → 35.53）
                let hits: Vec<super::offset::Hit> = c["offsets"].as_array().unwrap().iter().map(|o| super::offset::Hit { at: o["mvAt"].as_f64().unwrap(), orig: o["at"].as_f64().unwrap() }).collect();
                let m = super::offset::map(&hits).expect("画得出时间对应");
                (By::Shazam, Some(m), Some(amll()), MusicAddOpts::default())
            }
            _ => (By::Title, None, Some(amll()), MusicAddOpts::default()),
        };
        let p = Prepared {
            at: crate::util::now_ms(),
            id: Identified {
                by,
                meta: MusicMeta { title: s("title"), artist: s("artist"), album: s("album"), ..Default::default() },
                covers: vec![],
                song_dur: Some(if kind == "line" { audio_dur } else { song_dur }),
                mapping,
                alt_titles: vec![],
                shaky: false,
            },
            audio_dur: Some(audio_dur),
            has_video: mv,
            lyrics,
            subs: vec![],
            degraded: false,
        };
        let aid = core.lib.add(&NewAsset { kind: if mv { "video" } else { "audio" }.into(), title: format!("{} - {}", s("artist"), s("title")), path: asset.clone(), format: "MP4".into(), size: 1, ..Default::default() }).unwrap();
        core.lib.cache_set(aid, "music_meta", &serde_json::to_string(&p).unwrap()).unwrap();
        let t0 = std::time::Instant::now();
        let done = run(&core, host.clone(), aid, opts).await;
        let secs = t0.elapsed().as_secs_f64();
        // 对出来的歌词（写 TTML 之前，和 S3 一样逐字比）和写进 TTML、再读回来的（用户拿到的：不到八成的行有逐字时间时整份只写逐行）
        let (rep, raw) = match atk::take(&core) {
            Some((r, l)) => (Some(r), Some(l)),
            None => (None, None),
        };
        let back = done.as_ref().ok().and_then(|d| d.ttml.as_ref()).map(|t| read_ttml(t));
        let dump = |l: Option<&Lyrics>| -> Vec<serde_json::Value> {
            l.iter().flat_map(|l| l.lines.iter()).map(|l| serde_json::json!({"text": l.text, "start": l.start, "end": l.end, "syls": l.syls.iter().map(|x| serde_json::json!({"text": x.text, "start": x.start})).collect::<Vec<_>>()})).collect()
        };
        let r = serde_json::json!({"kind": kind, "id": id, "lang": c["lang"], "title": c["title"], "pack": pack, "seconds": secs, "audioDur": audio_dur,
            "done": done.as_ref().map(|d| serde_json::json!(d)).unwrap_or_else(|e| serde_json::json!({"error": format!("{e:#}")})),
            "report": rep, "lines": dump(back.as_ref()), "raw": dump(raw.as_ref())});
        eprintln!("{kind} {id} {} · {:.1} 秒 · {} · {}", s("title"), secs, r["done"]["lyricsTiming"], rep.as_ref().map(|r| format!("逐字 {} 行 / 逐行 {} 行 / 核对 {:?} / 退回 {:?}", r.word_lines, r.line_only, r.verified, r.fallback)).unwrap_or_default());
        results.push(r);
        std::fs::write(out.join("results.json"), serde_json::to_string_pretty(&results).unwrap()).unwrap();
    }
    assert!(!results.is_empty());
    for r in &results {
        assert!(r["done"]["error"].is_null(), "{}", r["done"]);
    }
}

/// 最后一步（交给「音乐」）进行中任务被取消：这一步照样做完——文件不删（「音乐」正用着它）、歌词文件写上、素材上记下「加过了」。
/// 原来另起的只有交给「音乐」那一下：一取消准备好的文件马上被删，歌进了「音乐」，Captae 这边却没有「加过了」
#[tokio::test]
async fn cancel_during_the_last_step_still_finishes_it() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), false, None));
    let fake = Arc::new(Fake { slow_add: Some(std::time::Duration::from_millis(500)), ..Default::default() });
    let tid = core.new_task_id();
    let (c, c2, h): (Core, Core, Arc<dyn MusicHost>) = (core.clone(), core.clone(), fake.clone());
    let t = tokio::spawn(async move { c2.run_task_as(tid, "music", "t".into(), Some(id), |rep| async move { Ok(serde_json::json!(add(&c, &h, id, MusicAddOpts::default(), &rep).await?)) }).await });
    for _ in 0..1500 {
        if !fake.added.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(fake.added.lock().unwrap().len(), 1, "已经交给「音乐」了");
    assert!(core.cancel_task(tid));
    assert_eq!(t.await.unwrap().unwrap_err().to_string(), crate::tasks::CANCELLED);
    let file = fake.added.lock().unwrap()[0].0.clone();
    assert!(file.exists(), "取消的那一刻「音乐」还在读这个文件：不删");
    assert!(core.lib.cache_get(id, "music").unwrap().is_none(), "还没加完，先不记");
    for _ in 0..300 {
        if core.lib.cache_get(id, "music").unwrap().is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let rec: MusicAdded = serde_json::from_str(&core.lib.cache_get(id, "music").unwrap().expect("加完以后记下了").0).unwrap();
    assert_eq!(rec.persistent_id.as_deref(), Some("A264200500E7F418"));
    assert!(file.exists(), "「音乐」直接用的是我们这份：留着");
    assert_eq!(rec.ttml.as_deref(), Some(src.with_extension("ttml").as_path()));
    assert!(src.with_extension("ttml").exists());
}

/// 没加成：素材旁边不留歌词文件（原来在加之前就写了）；上一次成功时写的那份也不被这次没成的盖掉
#[tokio::test]
async fn a_failed_add_leaves_no_lyrics_file_behind() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let id = put(&core, &src, &prepared(By::Shazam, Some(5.0), false, None));
    let bad = Arc::new(Fake { fail_add: Some("Music got an error".into()), ..Default::default() });
    run(&core, bad.clone(), id, MusicAddOpts::default()).await.unwrap_err();
    assert!(!src.with_extension("ttml").exists(), "没加成不留歌词文件");
    run(&core, Arc::new(Fake::default()), id, MusicAddOpts::default()).await.unwrap();
    let first = std::fs::read_to_string(src.with_extension("ttml")).unwrap();
    // 改了歌词再加、没成：上一次的那份原样
    let opts = MusicAddOpts { trim: false, ..Default::default() };
    run(&core, bad, id, opts).await.unwrap_err();
    assert_eq!(std::fs::read_to_string(src.with_extension("ttml")).unwrap(), first);

    // 素材旁边有一份别人写的同名 .ttml：我们的写成「名 (2).ttml」，再加一次还是用它，不再多出「名 (3).ttml」
    let d2 = d.path().join("b");
    std::fs::create_dir_all(&d2).unwrap();
    let src2 = song_file(&d2, false).unwrap();
    std::fs::write(src2.with_extension("ttml"), "<tt>别人的</tt>").unwrap();
    let id2 = put(&core, &src2, &prepared(By::Shazam, Some(5.0), false, None));
    let ours = d2.join("mv (2).ttml");
    for _ in 0..2 {
        let done = run(&core, Arc::new(Fake::default()), id2, MusicAddOpts::default()).await.unwrap();
        assert_eq!(done.ttml.as_deref(), Some(ours.as_path()));
    }
    assert!(!d2.join("mv (3).ttml").exists());
    assert_eq!(std::fs::read_to_string(src2.with_extension("ttml")).unwrap(), "<tt>别人的</tt>");
}

/// 加入用的是弹窗里看过的那一份认歌结果，存了多久都用它，不在这时悄悄重认
#[tokio::test]
async fn add_uses_what_the_dialog_showed_even_when_it_is_old() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    let core = core(&d.path().join("home")).await;
    let mut p = prepared(By::Shazam, Some(5.0), false, None);
    p.degraded = true;
    let id = put(&core, &src, &p);
    // 存了两天（结果不全的只算十分钟新鲜）
    core.lib.with_db(|db| Ok(db.execute("UPDATE asset_cache SET at = at - 172800000 WHERE asset_id = ?1 AND key = 'music_meta'", [id])?)).unwrap();
    let fake = Arc::new(Fake::default());
    let done = run(&core, fake.clone(), id, MusicAddOpts::default()).await.unwrap();
    assert_eq!((done.title.as_str(), done.lyrics_timing, done.trimmed), ("晴天", Timing::Syllable, Some([4.5, 35.5])));
    assert_eq!(*fake.shazam_calls.lock().unwrap(), 0, "没有重新认歌");
}

/// 同时加两条歌名一样的（同一首歌的两个来源）：各写各的文件，不抢同一个文件名
#[tokio::test]
async fn two_adds_of_the_same_song_get_two_files() {
    let d = tempfile::tempdir().unwrap();
    let Some(src) = song_file(d.path(), false) else { return eprintln!("skip: 没有 ffmpeg") };
    std::fs::create_dir_all(d.path().join("b")).unwrap();
    let src2 = song_file(&d.path().join("b"), false).unwrap();
    let core = core(&d.path().join("home")).await;
    let (id1, id2) = (put(&core, &src, &prepared(By::Shazam, Some(5.0), false, None)), put(&core, &src2, &prepared(By::Shazam, Some(5.0), false, None)));
    let (f1, f2) = (Arc::new(Fake::default()), Arc::new(Fake::default()));
    let opts = || MusicAddOpts { lyrics: LyricsChoice { use_: "none".into(), ..Default::default() }, ..Default::default() };
    let (a, b) = tokio::join!(run(&core, f1.clone(), id1, opts()), run(&core, f2.clone(), id2, opts()));
    let (pa, pb) = (a.unwrap().path.unwrap(), b.unwrap().path.unwrap());
    assert_ne!(pa, pb);
    assert!(pa.exists() && pb.exists());
    let mut names: Vec<String> = [&pa, &pb].iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
    names.sort();
    assert_eq!(names, ["周杰伦 - 晴天 (2).m4a", "周杰伦 - 晴天.m4a"]);
    // 做完以后名字放开了：占着的表是空的
    assert!(BUSY_OUT.lock().unwrap().iter().all(|p| !p.starts_with(d.path())));
}
