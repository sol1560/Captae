//! 本机对时间的测试。
//!
//! 不跑模型的（默认都跑）：`captae_align.py` 的切字、统一写法、繁转简、动态规划、行首修正用系统的 python3 直接调；
//! 整条（[`run`]、[`verify`]）用 `testkit` 喂假的识别结果（`plan --words`），当作装了语音识别、没装「更准的对时间」。
//! 没有 python3（3.9 起）的机器上打印一行跳过；设 `CAPTAE_TEST_ALIGN_REQUIRE=1` 时跳过算失败。
//!
//! 要真模型的在 `real.rs`（设 `CAPTAE_TEST_ALIGN_MODELS` 才跑）。

use super::testkit::{self, Fake};
use super::*;
use crate::music::lyrics::{Line, Source, Timing};
use crate::{Options, Paths};

// 链接借用装好的组件（symlink）只在类 Unix 上写了；真模型的测试只在 Mac 上跑
#[cfg(unix)]
mod real;

pub(crate) const REQUIRE: &str = "CAPTAE_TEST_ALIGN_REQUIRE";

pub(crate) fn require() -> bool {
    std::env::var_os(REQUIRE).is_some_and(|v| v == "1")
}

/// 系统的 python3；没有时打印一行跳过（设了 REQUIRE 时失败）
pub(crate) fn python(test: &str) -> Option<PathBuf> {
    let p = testkit::python();
    if p.is_none() {
        assert!(!require(), "{test}：没有 python3（3.9 起），而 {REQUIRE}=1 要求这条必须真的执行");
        eprintln!("跳过 {test}：没有 python3（3.9 起）");
    }
    p
}

async fn core(dir: &Path) -> Core {
    let paths = Paths::portable(dir);
    paths.ensure().unwrap();
    std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
}

/// 用 `python` 直接调脚本里的函数（`a` 是脚本模块）；打印的最后一行当 JSON 读回来
pub(crate) fn py(python: &Path, code: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("captae_align.py"), SCRIPT).unwrap();
    let head = format!("import sys, json\nsys.path.insert(0, {:?})\nimport captae_align as a\n", dir.path().display().to_string());
    let out = std::process::Command::new(python).arg("-c").arg(head + code).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let s = String::from_utf8_lossy(&out.stdout).to_string();
    serde_json::from_str(s.lines().last().unwrap_or("null")).unwrap()
}

fn cores(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|u| u[1].as_str().unwrap().to_string()).collect()
}

fn joined(v: &Value) -> String {
    v.as_array().unwrap().iter().map(|u| u[0].as_str().unwrap()).collect()
}

#[test]
fn script_splits_units_and_normalizes() {
    let Some(p) = python("script_splits_units_and_normalizes") else { return };
    let v = py(
        &p,
        r#"print(json.dumps({
 "zh": a.split_units("故事的小黄花，从出生那年"),
 "en": a.split_units("I'm  loving it, baby-girl!"),
 "lead": a.split_units("（啊）你好"),
 "ko": a.split_units("사랑해 요"),
 "mix": a.split_units("我爱 rock n roll"),
 "kana": a.norm("レモン", "ja"),
 "wide": a.norm("ＡＢＣ，Hey", "en"),
 "zhconv": a.to_simplified("們") == "们",
 "trad": a.norm("我們", "zh"),
}, ensure_ascii=False))"#,
    );
    // 中文每个字一段，标点挂在前一个字后面；拼回来就是原文
    assert_eq!(cores(&v["zh"]), ["故", "事", "的", "小", "黄", "花", "从", "出", "生", "那", "年"]);
    assert_eq!(joined(&v["zh"]), "故事的小黄花，从出生那年");
    // 拼音文字每个词一段：撇号在词里，连字符分开，空格和标点挂在前一个词后面
    assert_eq!(cores(&v["en"]), ["I'm", "loving", "it", "baby", "girl"]);
    assert_eq!(joined(&v["en"]), "I'm  loving it, baby-girl!");
    // 行首的标点挂在第一个字前面
    assert_eq!(v["lead"][0][0], "（啊）");
    assert_eq!(joined(&v["lead"]), "（啊）你好");
    // 韩文每个音节块一段
    assert_eq!(cores(&v["ko"]), ["사", "랑", "해", "요"]);
    // 中英混排：汉字按字、英文按词
    assert_eq!(cores(&v["mix"]), ["我", "爱", "rock", "n", "roll"]);
    // 片假名转平假名、全角转半角、大小写统一、去标点
    assert_eq!(v["kana"], "れもん");
    assert_eq!(v["wide"], "abchey");
    // 繁转简：zhconv 装在语音识别的环境里，系统的 python3 一般没有（没有就原样）
    if v["zhconv"] == true {
        assert_eq!(v["trad"], "我们");
    } else {
        assert_eq!(v["trad"], "我們");
        eprintln!("这台的 python3 没有 zhconv：繁转简在 real.rs 里用 Captae 装的语音识别环境测");
    }
}

#[test]
fn script_dynamic_programming_and_first_word() {
    let Some(p) = python("script_dynamic_programming_and_first_word") else { return };
    let v = py(
        &p,
        r#"U = lambda s: [{"norm": x} for x in s]
print(json.dumps({
 "gap": a.dp_align(U("abcde"), U("xabdey"), "zh"),
 "free": a.dp_align(U("cd"), U("abcdef"), "zh", free_ends=True),
 "sim": a.dp_align([{"norm": "loving"}], [{"norm": "lovin"}], "en"),
 "nosim": a.dp_align([{"norm": "我们"}], [{"norm": "我门"}], "zh"),
 "fix": a.first_word_fix([10.0, 10.8, 11.2], [10.3, 11.0, 11.5], 10.0),
 "keep": a.first_word_fix([10.2, 10.8, 11.2], [10.3, 11.0, 11.5], 10.0),
 "fill": a.fill_times([None, 1.0, None, None, 2.5, None], 6, 0.3),
}))"#,
    );
    // 识别多出来的字（x、y）跳过，歌词里没识别出来的字（c）对不上
    assert_eq!(v["gap"], json!([1, 2, null, 3, 4]));
    // 逐行细化时窗口两头多出来的不扣分
    assert_eq!(v["free"], json!([2, 3]));
    // 拼音文字差一点的词也算对上（中日韩只认一样的字）
    assert_eq!(v["sim"], json!([0]));
    assert_eq!(v["nosim"], json!([null]));
    // 第一个词贴着窗口开头：用第二个词的开始减平均词长（S3）
    let f: Vec<f64> = serde_json::from_value(v["fix"].clone()).unwrap();
    assert!((f[0] - 10.55).abs() < 1e-9 && f[1] == 10.8, "{f:?}");
    assert_eq!(v["keep"], json!([10.2, 10.8, 11.2]));
    // 没对上的字在前后锚点之间按字数插值，头尾按每字时长外推
    let f: Vec<f64> = serde_json::from_value(v["fill"].clone()).unwrap();
    for (a, b) in f.iter().zip([0.7, 1.0, 1.5, 2.0, 2.5, 2.8]) {
        assert!((a - b).abs() < 1e-9, "{f:?}");
    }
}

#[test]
fn script_falls_back_to_cpu() {
    // 识别先试 MPS（CTranslate2 的实验性后端）：报错、或者识别出的字不到歌词的一半，就用 CPU 再识别一遍，用字多的那份。不跑模型：换掉读音频和识别两步
    let Some(p) = python("script_falls_back_to_cpu") else { return };
    let v = py(
        &p,
        r#"import types
class Audio(list):
    ndim = 1
a.read_wav = lambda path: (Audio([0.0] * 16000 * 20), 16000)
a.sys = types.SimpleNamespace(platform="darwin", stdout=sys.stdout)
lines = [{"text": t, "start": None, "end": None, "target": True, "units": a.line_units(t, "zh")} for t in ["故事的小黄花", "从出生那年就飘着"]]
full = [{"word": c, "start": 1 + k * 0.3, "end": 1.2 + k * 0.3} for k, c in enumerate("故事的小黄花从出生那年就飘着")]
def run(mps):
    calls = []
    def tr(audio, spans, lang, model, models_dir, device, on):
        calls.append(device)
        if device == "mps":
            if mps == "error":
                raise RuntimeError("MPS backend failed")
            return full[:3] if mps == "few" else full
        return full
    a.transcribe = tr
    words, dev, dur = a.asr("x.wav", lines, "zh", "small", "/m", "auto", 20.0)
    return {"calls": calls, "device": dev, "words": len(words)}
print(json.dumps({k: run(k) for k in ["error", "few", "ok"]}))"#,
    );
    assert_eq!(v["error"], json!({"calls": ["mps", "cpu"], "device": "cpu", "words": 14}));
    assert_eq!(v["few"], json!({"calls": ["mps", "cpu"], "device": "cpu", "words": 14}));
    assert_eq!(v["ok"], json!({"calls": ["mps"], "device": "mps", "words": 14}));
}

#[test]
fn guesses_language_from_lyrics() {
    let t = |s: &str| guess_lang(&Lyrics::from_text(s, Source::User));
    assert_eq!(t("故事的小黄花\n从出生那年就飘着"), "zh");
    assert_eq!(t("夢ならばどれほどよかったでしょう\n未だにあなたのことを夢にみる"), "ja");
    assert_eq!(t("사랑해 요\n너를 사랑해"), "ko");
    assert_eq!(t("I'm in love with the shape of you\nWe push and pull"), "en");
    assert_eq!(t("Despacito\nQuiero respirar tu cuello despacito\nque le enseñes a mi boca"), "es");
    assert_eq!(t("我爱 rock and roll 的那一夜"), "zh");
    assert_eq!(t("123"), "en");
}

#[test]
fn verify_shift_rules() {
    let ext: Vec<Option<f64>> = (0..10).map(|i| Some(10.0 + i as f64 * 10.0)).collect();
    let pts = |f: &dyn Fn(usize) -> Option<f64>| -> Vec<(usize, f64)> { (0..10).filter_map(|i| f(i).map(|d| (i, d))).collect() };
    // 整份错开 2.1 秒（李白的 MV，S4）：都挪 2.1
    let s = verify_shifts(&ext, &pts(&|_| Some(2.1)));
    assert!(s.iter().all(|x| (x.unwrap() - 2.1).abs() < 1e-9), "{s:?}");
    // 中间剪过（晴天的 MV：14.36 → 35.55），第 5 行识别没对上：前一组管到第 4 行，后一组从第 6 行管到底，第 5 行不确定
    let s = verify_shifts(&ext, &pts(&|i| match i {
        0..=4 => Some(14.36),
        5 => None,
        _ => Some(35.55),
    }));
    assert!(s[..5].iter().all(|x| *x == Some(14.36)) && s[5].is_none() && s[6..].iter().all(|x| *x == Some(35.55)), "{s:?}");
    // 中间一行认到了别的地方（副歌重复）：丢掉，两边合成一组
    let s = verify_shifts(&ext, &pts(&|i| Some(if i == 3 { 30.0 } else { 1.0 })));
    assert!(s.iter().all(|x| *x == Some(1.0)), "{s:?}");
    // 对上的不到 3 行：不信
    let s = verify_shifts(&ext, &pts(&|i| (i < 2).then_some(1.0)));
    assert!(s.iter().all(Option::is_none), "{s:?}");
    // 开头只有一两行另有偏移：那几行不确定，后面的一组不往前管
    let s = verify_shifts(&ext, &pts(&|i| Some(if i == 0 { 9.0 } else { 1.0 })));
    assert!(s[0].is_none() && s[1..].iter().all(|x| *x == Some(1.0)), "{s:?}");
    // 外面没有时间的行不算；识别对得不好的行（不在 offs 里）跟着两边的组走
    let mut e2 = ext.clone();
    e2[4] = None;
    let mut p2 = pts(&|_| Some(1.0));
    p2.remove(6);
    let s = verify_shifts(&e2, &p2);
    assert!(s.iter().all(|x| *x == Some(1.0)), "两边都在同一组里，一样挪：{s:?}");
    // 挪完行的顺序乱了（后一组跑到前一组前面）：整个不信
    let s = verify_shifts(&ext, &pts(&|i| Some(if i < 5 { 0.0 } else { -45.0 })));
    assert!(s.iter().all(Option::is_none), "{s:?}");
}

#[test]
fn line_offset_compares_every_char() {
    use crate::music::lyrics::Syl;
    let syl = |t: &str, a: f64, b: f64| Syl { start: a, end: b, text: t.into() };
    // AMLL 的一行：「故事」一个音节、「的小」各一个
    let ext = Line { start: Some(10.0), end: Some(12.0), text: "故事的小".into(), syls: vec![syl("故事", 10.0, 11.0), syl("的", 11.0, 11.5), syl("小", 11.5, 12.0)], ..Default::default() };
    // 本机对出来的：第一个字早了 0.3 秒，后面的都晚 2.0 秒 → 取中位数 2.0（只比行开始会是 1.7）
    let got = vec![syl("故", 11.7, 12.0), syl("事", 12.5, 13.0), syl("的", 13.0, 13.5), syl("小，", 13.5, 14.0)];
    assert!((line_offset(&ext, &got).unwrap() - 2.0).abs() < 1e-9);
    // 只有逐行时间（LRCLIB）：比行开始
    let lrc = Line { start: Some(10.0), text: "故事的小".into(), ..Default::default() };
    assert!((line_offset(&lrc, &got).unwrap() - 1.7).abs() < 1e-9);
    // 两边的字对不上（外面的是另一种写法）：也比行开始
    let other = Line { syls: vec![syl("故事", 10.0, 11.0), syl("的", 11.0, 11.5), syl("花", 11.5, 12.0)], ..ext.clone() };
    assert!((line_offset(&other, &got).unwrap() - 1.7).abs() < 1e-9);
    assert!(line_offset(&ext, &[]).is_none());
}

fn timed_line(start: Option<f64>, text: &str) -> Line {
    Line { start, end: start.map(|s| s + 3.0), text: text.into(), ..Default::default() }
}

/// 用测试替身跑：`words` 是「识别结果」
async fn with_fake(test: &str, words: Vec<Value>) -> Option<(tempfile::TempDir, Core)> {
    let p = python(test)?;
    let d = tempfile::tempdir().unwrap();
    let c = core(d.path()).await;
    testkit::set(&c, Some(Fake { python: p, words }));
    assert!(available(&c).await);
    Some((d, c))
}

fn join_syls(l: &Line) -> String {
    l.syls.iter().map(|s| s.text.as_str()).collect()
}

#[tokio::test]
async fn aligns_text_only_lyrics_and_judges_precision() {
    let text = "故事的小黄花\n从出生那年就飘着\nI can't stop\n这一行识别不出来啊";
    let mut words = testkit::words_for("故事的小黄花", 10.0, 0.3);
    words.extend(testkit::words_for("从出生那年就飘着", 14.0, 0.3));
    words.extend(testkit::words_for("I can't stop", 18.0, 0.4));
    // 前奏的幻觉（S3：常被识别成「作词 作曲」）：只当锚点，不进歌词
    words.extend(testkit::words_for("作词作曲", 1.0, 0.3));
    let Some((_d, c)) = with_fake("aligns_text_only_lyrics_and_judges_precision", words).await else { return };
    let ly = Lyrics::from_text(text, Source::User);
    let (out, rep) = run(&c, Path::new("song.m4a"), &ly, None, None, |_| {}).await.unwrap();
    assert_eq!(rep.lang, "zh");
    assert!(!rep.separated && !rep.fa);
    let l = &out.lines;
    assert_eq!(l[0].syls.len(), 6);
    assert!((l[0].syls[0].start - 10.0).abs() < 0.01 && (l[0].syls[5].start - 11.5).abs() < 0.01, "{:?}", l[0].syls);
    assert!((l[1].start.unwrap() - 14.0).abs() < 0.01);
    // 写的是歌词原文（英文词连着后面的空格）
    for x in &l[..3] {
        assert_eq!(join_syls(x), x.text);
    }
    assert_eq!(l[2].syls.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["I ", "can't ", "stop"]);
    // 第 4 行一个字都没对上：只给逐行时间（夹在第 3 行后面），不硬猜逐字
    assert!(l[3].syls.is_empty() && l[3].start.unwrap() > l[2].start.unwrap(), "{:?}", l[3]);
    assert_eq!((rep.word_lines, rep.line_only), (3, 1));
    // 四行里三行有逐字时间：不到八成，整份算逐行
    assert_eq!(out.timing, Timing::Line);

    // 五行里四行有：八成，算逐字（中文每个字一段，记成音节级）
    let ly = Lyrics::from_text(&format!("{text}\n故事的小黄花"), Source::User);
    let mut w = testkit::fake(&c).unwrap();
    w.words.extend(testkit::words_for("故事的小黄花", 30.0, 0.3));
    testkit::set(&c, Some(w));
    let (out, _) = run(&c, Path::new("song.m4a"), &ly, None, None, |_| {}).await.unwrap();
    assert_eq!(out.timing, Timing::Syllable);
    // 重复的一句各对各的：第一遍在 10 秒，第二遍在 30 秒
    assert!((out.lines[0].start.unwrap() - 10.0).abs() < 0.01 && (out.lines[4].start.unwrap() - 30.0).abs() < 0.01);
    // 中间文件删干净了
    let left: Vec<_> = std::fs::read_dir(&c.paths.work).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test]
async fn line_times_are_windows_and_only_aligns_given_lines() {
    // 副歌重复：同一句在 10 秒、40 秒各唱一遍。外面给了逐行开始时间（LRCLIB 的样子），就在那一行的窗口里找
    let mut words = testkit::words_for("我们的爱", 10.0, 0.4);
    words.extend(testkit::words_for("过了就不再回来", 20.0, 0.3));
    words.extend(testkit::words_for("我们的爱", 40.0, 0.4));
    let Some((_d, c)) = with_fake("line_times_are_windows_and_only_aligns_given_lines", words).await else { return };
    let mut ly = Lyrics { lines: vec![timed_line(Some(39.8), "我们的爱")], source: Source::Lrclib, ..Default::default() };
    ly.lines[0].end = None;
    ly.recompute_timing();
    let (out, _) = run(&c, Path::new("song.m4a"), &ly, None, None, |_| {}).await.unwrap();
    assert!((out.lines[0].syls[0].start - 40.0).abs() < 0.01, "{:?}", out.lines[0].syls);

    // 只对第 2 行（中间剪过、落在不确定地方的那行）：别的行原样不动
    let syl = |t: &str, a: f64| crate::music::lyrics::Syl { start: a, end: a + 0.4, text: t.into() };
    let first = Line { start: Some(10.0), end: Some(11.6), text: "我们的爱".into(), syls: vec![syl("我", 10.0), syl("们", 10.4), syl("的", 10.8), syl("爱", 11.2)], ..Default::default() };
    let last = Line { start: Some(40.0), end: Some(41.6), text: "我们的爱".into(), syls: vec![syl("我", 40.0), syl("们", 40.4), syl("的", 40.8), syl("爱", 41.2)], ..Default::default() };
    let mut ly = Lyrics { lines: vec![first.clone(), timed_line(None, "过了就不再回来"), last.clone()], source: Source::Amll, ..Default::default() };
    ly.lines[1].end = None;
    let (out, rep) = run(&c, Path::new("song.m4a"), &ly, None, Some(&[1]), |_| {}).await.unwrap();
    assert_eq!(out.lines[0], first);
    assert_eq!(out.lines[2], last);
    assert!((out.lines[1].syls[0].start - 20.0).abs() < 0.01, "{:?}", out.lines[1]);
    assert_eq!(join_syls(&out.lines[1]), "过了就不再回来");
    assert_eq!((rep.word_lines, rep.line_only), (1, 0));
    assert_eq!(out.timing, Timing::Syllable);
}

#[tokio::test]
async fn verifies_outside_times_without_shazam() {
    // 外面的时间是原曲的；这段音频整份晚 2.1 秒（李白的 MV，S4）。第 5 行剪掉了一半，识别不出来
    let texts = ["故事的小黄花", "从出生那年就飘着", "童年的荡秋千", "随记忆一直晃到现在", "刮风这天我试过握着你手", "但偏偏雨渐渐大到我看你不见"];
    let starts = [10.0, 15.0, 20.0, 25.0, 30.0, 36.0];
    let mut words = vec![];
    for (k, (t, s)) in texts.iter().zip(starts).enumerate() {
        if k != 4 {
            words.extend(testkit::words_for(t, s + 2.1, 0.3));
        }
    }
    let Some((_d, c)) = with_fake("verifies_outside_times_without_shazam", words).await else { return };
    // 逐行时间（LRCLIB 的样子），只有开始
    let mut ly = Lyrics { lines: texts.iter().zip(starts).map(|(t, s)| Line { start: Some(s), text: t.to_string(), ..Default::default() }).collect(), source: Source::Lrclib, ..Default::default() };
    ly.recompute_timing();
    assert_eq!(ly.timing, Timing::Line);
    // 只核对（选的是「有时间就用」）：对上的行照外面的时间平移，不加逐字时间
    let (out, rep) = verify(&c, Path::new("mv.m4a"), &ly, None, false, |_| {}).await.unwrap();
    assert_eq!(rep.verified, Some([6, 0]), "第 5 行夹在同一组里，跟着一起挪");
    for (l, s) in out.lines.iter().zip(starts) {
        assert!((l.start.unwrap() - (s + 2.1)).abs() < 1e-6 && l.syls.is_empty(), "{l:?}");
    }
    assert_eq!(out.timing, Timing::Line);
    // 要对到每个字：核对上以后拿平移过的时间当窗口求逐字时间；第 5 行识别不出来，只有逐行时间
    let (out, rep) = verify(&c, Path::new("mv.m4a"), &ly, None, true, |_| {}).await.unwrap();
    assert_eq!(rep.verified, Some([6, 0]));
    assert!((out.lines[0].syls[0].start - 12.1).abs() < 0.01, "{:?}", out.lines[0]);
    assert!(out.lines[4].syls.is_empty() && (out.lines[4].start.unwrap() - 32.1).abs() < 1e-6);
    assert_eq!(rep.word_lines, 5);
    assert_eq!(out.timing, Timing::Syllable);

    // 中间剪过：前三行晚 1 秒，后三行晚 20 秒，第 4 行一个字都识别不出来 → 前后各一组，第 4 行不确定、本机对（只有逐行时间）
    let mut words = vec![];
    for (k, (t, s)) in texts.iter().zip(starts).enumerate() {
        match k {
            0..=2 => words.extend(testkit::words_for(t, s + 1.0, 0.3)),
            3 => {}
            _ => words.extend(testkit::words_for(t, s + 20.0, 0.3)),
        }
    }
    testkit::set(&c, Some(Fake { python: testkit::fake(&c).unwrap().python, words }));
    let mut ly2 = ly.clone();
    ly2.lines.push(Line { start: Some(42.0), text: "随记忆一直晃到现在".into(), ..Default::default() });
    let mut w = testkit::fake(&c).unwrap();
    w.words.extend(testkit::words_for("随记忆一直晃到现在", 62.0, 0.3));
    testkit::set(&c, Some(w));
    let (out, rep) = verify(&c, Path::new("mv.m4a"), &ly2, None, false, |_| {}).await.unwrap();
    assert_eq!(rep.verified, Some([6, 1]), "{rep:?}");
    assert!((out.lines[0].start.unwrap() - 11.0).abs() < 1e-6 && (out.lines[5].start.unwrap() - 56.0).abs() < 1e-6);
    let l3 = &out.lines[3];
    assert!(l3.syls.is_empty() && l3.start.unwrap() > out.lines[2].start.unwrap() && l3.start.unwrap() < out.lines[4].start.unwrap(), "{l3:?}");
}

#[tokio::test]
async fn pack_status_and_remove_leave_nothing() {
    let d = tempfile::tempdir().unwrap();
    let c = core(d.path()).await;
    let st = pack_status(&c);
    assert!(!st.ok && st.bytes == (PIP_EST + MODELS_EST) as u64, "没装时是要下载多大");
    // 装好的样子：环境、两个模型、记号
    let v = venv(&c);
    std::fs::create_dir_all(v.join("bin")).unwrap();
    std::fs::write(v.join("bin/python3"), b"").unwrap();
    let m = c.paths.data.join("models");
    for (dir, f) in MODEL_DIRS.iter().zip(MODEL_FILES) {
        let snap = m.join(dir).join("snapshots/abc");
        std::fs::create_dir_all(&snap).unwrap();
        std::fs::write(snap.join(f), b"x").unwrap();
        std::fs::create_dir_all(m.join(".locks").join(dir)).unwrap();
    }
    // 语音识别的模型不能被删
    let whisper = m.join("models--Systran--faster-whisper-small/snapshots/abc");
    std::fs::create_dir_all(&whisper).unwrap();
    std::fs::write(whisper.join("model.bin"), b"x").unwrap();
    assert!(!pack_status(&c).ok, "没有记号（没装完、没试运行过）不算装好");
    std::fs::write(v.join("captae-pack.json"), br#"{"bytes": 3400000000}"#).unwrap();
    assert_eq!(pack_status(&c), PackStatus { ok: true, bytes: 3_400_000_000 });
    // 模型少一个就不算
    let a = m.join(MODEL_DIRS[1]);
    std::fs::rename(&a, m.join("moved")).unwrap();
    assert!(!pack_status(&c).ok);
    std::fs::rename(m.join("moved"), &a).unwrap();
    remove(&c).await.unwrap();
    assert!(!v.exists() && MODEL_DIRS.iter().all(|x| !m.join(x).exists()) && !m.join(".locks").exists());
    assert!(whisper.join("model.bin").exists());
    assert!(!pack_status(&c).ok);
    // 没装时删也不报错
    remove(&c).await.unwrap();
}

#[tokio::test]
async fn pack_commands_check_the_key() {
    let d = tempfile::tempdir().unwrap();
    let c = core(d.path()).await;
    let e = crate::ops::music::pack_install(&c, "separate").await.unwrap_err().to_string();
    if cfg!(target_os = "macos") {
        assert!(e.contains("separate"), "{e}");
    } else {
        assert!(e.contains("Mac"), "{e}");
    }
    assert!(crate::ops::music::pack_remove(&c, "whisper").await.is_err());
    // deps_status 只在 Mac 版多一项 musicAlign（带 bytes）
    let v = crate::ops::app::deps_status(&c).await;
    let a = v.as_array().unwrap().iter().find(|x| x["key"] == "musicAlign").cloned();
    assert_eq!(a.is_some(), cfg!(target_os = "macos"));
    if let Some(a) = a {
        assert_eq!(a["ok"], false);
        assert!(a["bytes"].as_u64().unwrap() > 1_000_000_000);
    }
}
