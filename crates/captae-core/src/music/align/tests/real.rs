//! 要真模型的测试（照搜画面的做法）：设 `CAPTAE_TEST_ALIGN_MODELS=<Captae 的数据目录>` 才跑，里面要有 Captae 自己装好的
//! 语音识别（`venv`、`models/models--Systran--faster-whisper-*`），`real_pack_*` 还要「更准的对时间」（`venv-align` 和两个模型）。
//! 没设就跳过；验收时再设 `CAPTAE_TEST_ALIGN_REQUIRE=1`，找不到就失败（跳过只打印一行、测试照样算通过，搜画面那边这样看错过一次）。
//! 测试歌曲在维护者本机 `work/apple-music/songs/`（没有也跳过，REQUIRE 时失败）。
//!
//! `CAPTAE_TEST_ALIGN_MODELS=…/work/apple-music/m3/home/data CAPTAE_TEST_ALIGN_REQUIRE=1 cargo test -p captae-core --lib music::align::tests::real -- --nocapture --test-threads 1`

use super::*;
use crate::music::lyrics::{is_cjk, ttml};

const ENV: &str = "CAPTAE_TEST_ALIGN_MODELS";

/// 数据目录；`pack` 为真时还要「更准的对时间」装好了
fn data_dir(test: &str, pack: bool) -> Option<PathBuf> {
    let set = std::env::var_os(ENV).map(PathBuf::from);
    let py = |d: &Path, v: &str| d.join(v).join(if cfg!(windows) { "Scripts/python.exe" } else { "bin/python3" });
    let has_whisper = |d: &Path| py(d, "venv").exists() && std::fs::read_dir(d.join("models")).is_ok_and(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with("models--Systran--faster-whisper-")));
    let has_pack = |d: &Path| py(d, "venv-align").exists() && d.join("venv-align/captae-pack.json").exists();
    let ok = set.clone().filter(|d| has_whisper(d) && (!pack || has_pack(d)));
    if ok.is_none() {
        let why = match &set {
            None => format!("没有设 {ENV}（指到 Captae 装过组件的数据目录）"),
            Some(d) if !has_whisper(d) => format!("{ENV} 指的 {} 里没有 Captae 装的语音识别", d.display()),
            Some(d) => format!("{ENV} 指的 {} 里没有装好的「更准的对时间」", d.display()),
        };
        assert!(!require(), "{test}：{why}，而 {REQUIRE}=1 要求这条必须真的执行");
        eprintln!("跳过 {test}：{why}");
    }
    ok
}

fn songs(test: &str) -> Option<PathBuf> {
    let s = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/apple-music/songs");
    if !s.join("manifest.json").exists() {
        assert!(!require(), "{test}：没有测试歌曲（work/apple-music/songs），而 {REQUIRE}=1 要求这条必须真的执行");
        eprintln!("跳过 {test}：没有测试歌曲（work/apple-music/songs，只在维护者本机）");
        return None;
    }
    Some(s)
}

/// 一个新的 Core，组件借用 `data` 里装好的（链过来，不复制几个 GB）
async fn borrow(data: &Path, dir: &Path) -> Core {
    let c = core(dir).await;
    for name in ["models", "venv-align"] {
        if data.join(name).exists() {
            let to = c.paths.data.join(name);
            let _ = std::fs::remove_dir_all(&to);
            std::os::unix::fs::symlink(data.join(name), &to).unwrap();
        }
    }
    let py = data.join("venv/bin/python3");
    c.patch_settings(&json!({"pythonPath": py.display().to_string(), "whisperModel": "small"})).unwrap();
    c
}

#[test]
fn real_script_converts_traditional_with_zhconv() {
    let Some(d) = data_dir("real_script_converts_traditional_with_zhconv", false) else { return };
    // 语音识别的环境里装了 zhconv（M3 起和 faster-whisper 一起装）：唱国语时识别出的繁体转成简体再比
    let v = py(&d.join("venv/bin/python3"), r#"print(json.dumps([a.norm("我們的愛", "zh"), a.norm("後來", "zh"), a.norm("頭髮", "ja")], ensure_ascii=False))"#);
    assert_eq!(v, json!(["我们的爱", "后来", "頭髮"]), "日文不转");
}

/// 拿一首中文歌（丑人多作怪，S3 的速度测试也用它）的 AMLL 歌词只当文字，对完和 AMLL 的逐字时间比：回每个字的误差（秒）和用了多少时间
async fn chinese_song(c: &Core, songs: &Path) -> (Vec<f64>, usize, usize, Report) {
    let id = "1544722551";
    let truth = ttml::parse(&std::fs::read_to_string(songs.join(id).join("amll.ttml")).unwrap(), Source::Amll).unwrap();
    let text: String = truth.lines.iter().map(|l| l.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    let ly = Lyrics::from_text(&text, Source::User);
    let truth_lines: Vec<&Line> = truth.lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
    assert_eq!(truth_lines.len(), ly.lines.len());
    let (out, rep) = run(c, &songs.join(id).join("orig.m4a"), &ly, Some("zh"), None, |_| {}).await.unwrap();
    // 每个汉字的开始：AMLL 一个音节几个字就在音节的时间里平分（S3 的评法）
    let mut err = vec![];
    let (mut units, mut lines_word) = (0, 0);
    for (t, o) in truth_lines.iter().zip(&out.lines) {
        let tc: Vec<f64> = t
            .syls
            .iter()
            .flat_map(|s| {
                let cs: Vec<char> = s.text.chars().filter(|c| is_cjk(*c)).collect();
                let n = cs.len().max(1) as f64;
                (0..cs.len()).map(move |k| s.start + (s.end - s.start) * k as f64 / n)
            })
            .collect();
        units += tc.len();
        let oc: Vec<f64> = o.syls.iter().filter(|s| s.text.chars().any(is_cjk)).map(|s| s.start).collect();
        if oc.len() == tc.len() && !oc.is_empty() {
            lines_word += 1;
            err.extend(tc.iter().zip(&oc).map(|(a, b)| (a - b).abs()));
        }
    }
    let _ = lines_word;
    (err, units, out.lines.iter().filter(|l| !l.syls.is_empty()).count(), rep)
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

#[tokio::test]
async fn real_whisper_aligns_a_chinese_song() {
    let Some(d) = data_dir("real_whisper_aligns_a_chinese_song", false) else { return };
    let Some(songs) = songs("real_whisper_aligns_a_chinese_song") else { return };
    let tmp = tempfile::tempdir().unwrap();
    let c = borrow(&d, tmp.path()).await;
    testkit::no_pack(&c, true);
    let t0 = std::time::Instant::now();
    let (mut err, units, word_lines, rep) = chinese_song(&c, &songs).await;
    let med = median(&mut err);
    eprintln!("只用语音识别：{} 个字里 {} 个有逐字时间，中位误差 {:.0} 毫秒，{} 行有逐字时间，{:.1} 秒，{:?}", units, err.len(), med * 1000.0, word_lines, t0.elapsed().as_secs_f64(), rep);
    assert!(!rep.separated && !rep.fa);
    // S3：这首只用识别（small）中位 65 毫秒、65% 的字有逐字时间
    assert!(med < 0.3, "中位误差 {med}");
    assert!(err.len() * 2 >= units, "有逐字时间的字不到一半：{}/{units}", err.len());
}

#[tokio::test]
async fn real_pack_aligns_a_chinese_song() {
    let Some(d) = data_dir("real_pack_aligns_a_chinese_song", true) else { return };
    let Some(songs) = songs("real_pack_aligns_a_chinese_song") else { return };
    let tmp = tempfile::tempdir().unwrap();
    let c = borrow(&d, tmp.path()).await;
    assert!(pack_status(&c).ok);
    let t0 = std::time::Instant::now();
    let (mut err, units, _, rep) = chinese_song(&c, &songs).await;
    let med = median(&mut err);
    eprintln!("分离 + 识别 + 精确对齐：{} 个字里 {} 个有逐字时间，中位误差 {:.0} 毫秒，{:.1} 秒，{:?}", units, err.len(), med * 1000.0, t0.elapsed().as_secs_f64(), rep);
    assert!(rep.separated && rep.fa && rep.fallback.is_none(), "{rep:?}");
    // S3：这首分离 + 精确对齐（行时间来自识别）中位 40 毫秒，每个字都有时间
    assert!(med < 0.15, "中位误差 {med}");
    assert!(err.len() * 10 >= units * 9, "有逐字时间的字不到九成：{}/{units}", err.len());
}

/// （12-07）老的语音识别环境没有 zhconv：对中文歌之前自己补装（`ensure_zhconv`，0.2 MB，从 PyPI）。
/// 会改那个数据目录里的环境（先卸掉 zhconv 再看它装回来），所以另外要设 `CAPTAE_TEST_ALIGN_ZHCONV=1` 才跑；用的是那个数据目录自己（不是借出去的），
/// 因为补装只往 Captae 自己建的环境里装
#[tokio::test]
async fn real_whisper_reinstalls_missing_zhconv() {
    if std::env::var_os("CAPTAE_TEST_ALIGN_ZHCONV").is_none() {
        return eprintln!("跳过 real_whisper_reinstalls_missing_zhconv：会改数据目录里的环境，设 CAPTAE_TEST_ALIGN_ZHCONV=1 才跑");
    }
    let Some(d) = data_dir("real_whisper_reinstalls_missing_zhconv", false) else { return };
    let Some(songs) = songs("real_whisper_reinstalls_missing_zhconv") else { return };
    assert_eq!(d.file_name().and_then(|n| n.to_str()), Some("data"), "{ENV} 要指到 <CAPTAE_HOME>/data");
    let paths = crate::Paths::portable(d.parent().unwrap());
    let c = Core::open(crate::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
    testkit::no_pack(&c, true);
    let py = d.join("venv/bin/python3");
    let has = |py: &Path| std::process::Command::new(py).args(["-c", "import zhconv"]).status().is_ok_and(|s| s.success());
    let st = std::process::Command::new(&py).args(["-m", "pip", "uninstall", "-y", "-q", "zhconv"]).status().unwrap();
    assert!(st.success() && !has(&py), "先卸掉 zhconv");
    let (mut err, units, _, rep) = chinese_song(&c, &songs).await;
    assert!(has(&py), "对中文歌之前补装了 zhconv");
    assert!(!rep.no_zhconv, "{rep:?}");
    let med = median(&mut err);
    eprintln!("补装 zhconv 以后只用语音识别：{} 个字里 {} 个有逐字时间，中位误差 {:.0} 毫秒", units, err.len(), med * 1000.0);
    assert!(med < 0.3, "中位误差 {med}");
}
