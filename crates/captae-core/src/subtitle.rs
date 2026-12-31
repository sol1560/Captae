//! 字幕：两条路径。
//! - 平台字幕：yt-dlp `--write-subs --write-auto-subs`，速度快、准确
//! - 本地识别：faster-whisper（参考 Buzz 的做法，以 sidecar 进程运行，模型按需下载）
//!
//! 导出 SRT / VTT / TXT；可选调用 OpenAI 兼容接口（本地 Ollama 或远程）翻译；
//! 烧录见 `ffmpeg::burn_subtitles`。识别出的文字写回素材库，参与全文检索。

use crate::queue::Core;
use crate::tools::Tool;
use crate::tr;
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, BufReader};

pub const WHISPER_SCRIPT: &str = include_str!("../../../scripts/captae_whisper.py");

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// 先试平台字幕，没有再本地识别
    #[default]
    Auto,
    Platform,
    Whisper,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct SubOpts {
    pub source: Source,
    /// 语言代码，如 zh / en；None 表示自动
    pub language: Option<String>,
    /// srt / vtt / txt
    pub format: String,
    /// 翻译成哪种语言（要在设置里填「AI 模型」）
    pub translate_to: Option<String>,
    pub model: Option<String>,
    /// 翻译了的话，字幕里原文、译文都写（双语，2026-11-30）：SRT / VTT 一句两行（译文在上），TXT 两行一组，嵌进画面时译文在上、原文在下小一号
    pub bilingual: bool,
    /// 译文不用 AI 模型翻，下网站上的这一条字幕当译文（字幕列表里的完整代码：别的语言的人工字幕，或者 YouTube 自动翻译的那条），
    /// 按时间对到原文上（[`align_to`]）。要和 `translate_to` 一起给（2026-12-17）
    pub translate_track: Option<String>,
}

impl Default for SubOpts {
    fn default() -> Self {
        SubOpts { source: Source::Auto, language: None, format: "srt".into(), translate_to: None, model: None, bilingual: false, translate_track: None }
    }
}

/// 字幕怎么放进视频（2026-12-17）：另存一份新视频，原文件不动
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Embed {
    /// 字幕轨：不重新编码，几秒就好；播放器里能开关、换语言（MP4 / MOV 是 mov_text，MKV 是带样式的 ASS，WebM 是 WebVTT）
    Track,
    /// 烧进画面：重新编码，放到哪里都看得到
    Burn,
}

impl Embed {
    /// 命令参数 → 放法：`embed` 给了就按它（"track" / "burn"，"none" 是不放）；没给时照旧看 `burn`
    pub fn from_args(burn: bool, embed: Option<&str>) -> Option<Embed> {
        match embed {
            Some("track") => Some(Embed::Track),
            Some("burn") => Some(Embed::Burn),
            Some(_) => None,
            None => burn.then_some(Embed::Burn),
        }
    }
}

/// 字幕的样子（烧进画面、MKV 的字幕轨用；2026-12-17，用户要「像 Apple 那种」，两种都给、让用的人选）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubStyle {
    /// 半透明暗底：一整块圆不了角的暗底托着两行字（苹果系统字幕默认的那种），亮画面、白底上也最清楚
    #[default]
    Plate,
    /// 柔光：没有底板，字外面一圈柔和的暗光
    Glow,
}

impl SubStyle {
    pub fn parse(s: Option<&str>) -> SubStyle {
        match s {
            Some("glow") => SubStyle::Glow,
            _ => SubStyle::Plate,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SubResult {
    pub path: PathBuf,
    pub source: &'static str,
    pub language: Option<String>,
    pub cues: usize,
    /// 字幕内容本身（烧录时用，不管导出的是什么格式）。双语时每句是「译文\n原文」
    #[serde(skip)]
    pub list: Vec<Cue>,
    /// 双语时的原文、译文两份（时间一样），嵌进画面时用两种样式（burn_result）
    #[serde(skip)]
    pub pair: Option<(Vec<Cue>, Vec<Cue>)>,
    /// 译文的语言代码（zh、en……），放进字幕轨时标语言用；没翻译、认不出是 None
    #[serde(skip)]
    pub trans_lang: Option<String>,
}

/// 网站上能下载的一条字幕。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// yt-dlp 的语言代码，如 en、zh-Hans、en-orig
    pub code: String,
    /// 界面上显示的名字，如 English、中文（简体）
    pub name: String,
    /// 网站自动生成的字幕
    pub auto: bool,
}

/// B 站的 AI 字幕：yt-dlp 的 B 站提取器照搬 B 站的语言代码 `ai-zh`、`ai-en`，放在人工字幕（`subtitles`）里
pub fn is_ai_code(code: &str) -> bool {
    code.len() > 3 && code[..3].eq_ignore_ascii_case("ai-")
}

/// 字幕代码的语言（不带地区、文字）：`zh-Hans` → `zh`，`en-orig` → `en`，B 站 AI 字幕 `ai-zh` → `zh`（原来取成 `ai`，排序、挑语言都错）
pub fn lang_base(code: &str) -> String {
    let c = if is_ai_code(code) { &code[3..] } else { code };
    c.split(['-', '_']).next().unwrap_or(c).to_ascii_lowercase()
}

/// 从 yt-dlp `-J` 的信息里读出字幕列表。人工字幕全列；自动字幕只列原始语言
/// （YouTube 会把自动字幕机翻成上百种语言，那些不列）。B 站的 AI 字幕（`ai-zh`）算自动生成：同一种语言有人工的 CC 字幕时人工的在前
pub fn tracks_from_info(v: &serde_json::Value) -> Vec<Track> {
    let skip = |k: &str| matches!(k, "live_chat" | "danmaku" | "rechat" | "comments");
    let name_of = |k: &str, e: &serde_json::Value| {
        e.as_array()
            .and_then(|a| a.iter().find_map(|x| x.get("name").and_then(serde_json::Value::as_str)))
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| k.to_string())
    };
    let mut out: Vec<Track> = vec![];
    if let Some(m) = v.get("subtitles").and_then(serde_json::Value::as_object) {
        for (k, e) in m {
            if skip(k) {
                continue;
            }
            // B 站的 AI 字幕没有名字（yt-dlp 只给代码）：名字用去掉 ai- 的代码，界面按 auto 加「自动生成」
            let ai = is_ai_code(k);
            let name = name_of(k, e);
            let name = if ai && name == *k { k[3..].to_string() } else { name };
            out.push(Track { code: k.clone(), name, auto: ai });
        }
    }
    let base = |c: &str| lang_base(c);
    if let Some(m) = v.get("automatic_captions").and_then(serde_json::Value::as_object) {
        let orig: Vec<&String> = m.keys().filter(|k| k.ends_with("-orig")).collect();
        let keys: Vec<&String> = if !orig.is_empty() {
            orig
        } else if m.len() <= 6 {
            m.keys().collect()
        } else {
            vec![]
        };
        for k in keys {
            if skip(k) || out.iter().any(|t| !t.auto && base(&t.code) == base(k)) {
                continue;
            }
            let n = name_of(k, &m[k]);
            let n = n.trim_end_matches(" (Original)").trim_end_matches("（原始）").to_string();
            // 名字不带「（自动生成）」：界面按 auto 自己加（跟着界面语言）
            out.push(Track { code: k.clone(), name: n, auto: true });
        }
    }
    out.sort_by(|a, b| (a.auto, &a.code).cmp(&(b.auto, &b.code)));
    out
}

/// YouTube 能自动翻译成哪些语言（`automatic_captions` 里不带 `-orig` 的那些代码：把原语言的自动字幕机翻过去）。
/// 只有带 `-orig` 的（YouTube 的写法）才算；别的网站的自动字幕在 [`tracks_from_info`] 里已经列了
pub fn auto_translations_from_info(v: &serde_json::Value) -> Vec<String> {
    let Some(m) = v.get("automatic_captions").and_then(serde_json::Value::as_object) else { return vec![] };
    if !m.keys().any(|k| k.ends_with("-orig")) {
        return vec![];
    }
    m.keys().filter(|k| !k.ends_with("-orig") && !matches!(k.as_str(), "live_chat" | "danmaku" | "rechat" | "comments")).cloned().collect()
}

/// 问 yt-dlp 这个网页有哪些字幕（不下载视频）。
pub async fn tracks(core: &Core, url: &str) -> Result<Vec<Track>> {
    Ok(tracks_full(core, url).await?.0)
}

/// 同 [`tracks`]，另外回 YouTube 能自动翻译成的语言（[`auto_translations_from_info`]）
pub async fn tracks_full(core: &Core, url: &str) -> Result<(Vec<Track>, Vec<String>)> {
    if !url.starts_with("http") {
        return Ok((vec![], vec![]));
    }
    crate::net::guard_url(&core.toolbox(), url).await?;
    let mut c = core.toolbox().command(Tool::YtDlp)?;
    c.args(["-J", "--skip-download", "--no-playlist", "--no-warnings", "--"]).arg(url);
    let out = tokio::time::timeout(std::time::Duration::from_secs(90), crate::tools::run_ok(c)).await.map_err(|_| anyhow!(tr!("读取网站信息超时了")))??;
    let v: serde_json::Value = serde_json::from_slice(&out).context(tr!("网站信息无法解析"))?;
    Ok((tracks_from_info(&v), auto_translations_from_info(&v)))
}

/// 字幕面板里「译文从哪来」能选的一条网站字幕
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SecondOpt {
    pub code: String,
    pub name: String,
    /// track：网站上的人工字幕；auto：网站自动生成的（B 站 AI 字幕这类）；yt：YouTube 自动翻译
    pub kind: &'static str,
}

/// 字幕代码和界面语言有多对得上：0 是不对，越大越好。简体中文界面先要简体（zh-Hans、zh-CN），繁体中文界面先要繁体，都没有时另一种也算
pub fn ui_lang_score(code: &str, ui: &str) -> u8 {
    let c = code.to_ascii_lowercase();
    let c = c.strip_prefix("ai-").unwrap_or(&c);
    let base = c.split(['-', '_']).next().unwrap_or(c);
    let ui = ui.to_ascii_lowercase();
    let ui_base = ui.split('-').next().unwrap_or(&ui);
    if base != ui_base {
        return 0;
    }
    if base != "zh" {
        return if c == ui_base { 3 } else { 2 };
    }
    let hant = ["zh-hant", "zh-tw", "zh-hk", "zh-mo"].iter().any(|p| c.starts_with(p));
    let want_hant = ui == "zh-tw";
    match (hant == want_hant, c == "zh") {
        (true, _) => 3,
        (false, true) => 2,
        (false, false) => 1,
    }
}

/// 「译文从哪来」的网站字幕，好的在前：界面语言的人工字幕 → 网站自动生成的 → YouTube 自动翻译（`yt` 为真时才有，只取最对得上的一条）
pub fn second_options(tracks: &[Track], auto_trans: &[String], ui: &str, yt: bool) -> Vec<SecondOpt> {
    let mut v: Vec<(u8, u8, SecondOpt)> = tracks
        .iter()
        .filter_map(|t| {
            let s = ui_lang_score(&t.code, ui);
            (s > 0).then(|| (if t.auto { 1 } else { 2 }, s, SecondOpt { code: t.code.clone(), name: t.name.clone(), kind: if t.auto { "auto" } else { "track" } }))
        })
        .collect();
    if yt {
        // 同样对得上时要带文字写法的（zh-Hans、zh-Hant 是 YouTube 自动翻译的正式代码；列表里的 zh-CN 是没有名字的别名）
        let script = |c: &str| c.to_ascii_lowercase().contains("-han");
        // 和网站上某条字幕同一个代码的不要：按代码下载时 yt-dlp 先给人工字幕，下到的不是自动翻译
        let best = auto_trans.iter().filter(|c| !tracks.iter().any(|t| &t.code == *c)).map(|c| (ui_lang_score(c, ui), script(c), c)).filter(|(s, _, _)| *s > 0).fold(None, |m: Option<(u8, bool, &String)>, x| match m {
            Some(m) if (m.0, m.1) >= (x.0, x.1) => Some(m),
            _ => Some(x),
        });
        if let Some((s, _, c)) = best {
            v.push((0, s, SecondOpt { code: c.clone(), name: c.clone(), kind: "yt" }));
        }
    }
    v.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    v.into_iter().map(|x| x.2).collect()
}

/// 翻译的目标（界面传来的语言名字，或者 AI 助手给的代码）→ 语言代码，放进字幕轨时标语言用
pub fn target_code(to: &str) -> Option<String> {
    let t = to.trim();
    let named = match t {
        "中文" | "简体中文" | "繁體中文" | "Chinese" => Some("zh"),
        "English" | "英文" => Some("en"),
        "日本語" | "Japanese" => Some("ja"),
        "한국어" | "Korean" => Some("ko"),
        "Deutsch" | "German" => Some("de"),
        "Español" | "Spanish" => Some("es"),
        "Français" | "French" => Some("fr"),
        _ => None,
    };
    named.map(str::to_string).or_else(|| (t.len() <= 8 && !t.is_empty() && t.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_')).then(|| lang_base(t)))
}

/// 网站上下的另一种语言的字幕对到原文上：时间以原文为准，另一条每句按中点归到原文的哪一句（一句只归一次），
/// 中点不在任何一句里的归到最近的那句（2 秒以内，再远的是片头片尾的译者署名这类，不要）。
/// 回的和原文一样多、时间一样，没对上的那句文字是空的。两边分句常常不一样（YouTube 自动翻译是按自动字幕分的）
pub fn align_to(base: &[Cue], other: &[Cue]) -> Vec<Cue> {
    let mut parts: Vec<Vec<String>> = vec![vec![]; base.len()];
    for o in other {
        // 网站字幕一句里自带的换行合成一行（双语时译文那行自己会折）
        let text = one_line(&o.text);
        let text = text.as_str();
        if text.is_empty() {
            continue;
        }
        let mid = (o.start + o.end) / 2.0;
        let gap = |b: &Cue| if mid < b.start { b.start - mid } else if mid >= b.end { mid - b.end } else { 0.0 };
        let best = base.iter().enumerate().map(|(i, b)| (gap(b), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = best.filter(|(g, _)| *g <= 2.0) {
            // YouTube 自动字幕逐词滚动，相邻两条可能一样：不重复接
            if parts[i].last().map(String::as_str) != Some(text) {
                parts[i].push(text.to_string());
            }
        }
    }
    base.iter().zip(parts).map(|(b, p)| Cue { start: b.start, end: b.end, text: join_pieces(&p) }).collect()
}

/// 每句都合成一行（[`one_line`]）：放进字幕轨时用，换行交给播放器
fn flat(c: &[Cue]) -> Vec<Cue> {
    c.iter().map(|c| Cue { start: c.start, end: c.end, text: one_line(&c.text) }).collect()
}

/// 一句里的几行合成一行（中日韩文字相接不加空格）：放进视频时让字幕库按画面宽度自己折行，不照网站分的行（双语时一句会变成三四行）
fn one_line(text: &str) -> String {
    join_pieces(&text.lines().map(str::to_string).collect::<Vec<_>>())
}

/// 几段字连成一句：中日韩文字相接不加空格，别的加一个
fn join_pieces(p: &[String]) -> String {
    let cjk = |c: char| matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
    let mut s = String::new();
    for x in p {
        let x = x.trim();
        if !s.is_empty() && !(s.chars().last().is_some_and(cjk) && x.chars().next().is_some_and(cjk)) {
            s.push(' ');
        }
        s.push_str(x);
    }
    s
}

/// 本地识别组件（faster-whisper）装好了没有。
pub async fn whisper_available(tools: &crate::tools::Toolbox) -> bool {
    match tools.command(Tool::Python) {
        Ok(mut c) => crate::tools::output(c.args(["-c", "import faster_whisper"])).await.map(|o| o.status.success()).unwrap_or(false),
        Err(_) => false,
    }
}

/// 把 run 的结果烧进画面：按选的样式写一份 ASS（[`styled_ass`]，单语、双语都是），读不出画面大小时照旧用 SRT（[`burn`]）
pub async fn burn_result(core: &Core, video: &Path, r: &SubResult, style: SubStyle, on: impl FnMut(f64)) -> Result<PathBuf> {
    let (orig, main) = match &r.pair {
        Some((orig, trans)) => (Some(&orig[..]), &trans[..]),
        None => (None, &r.list[..]),
    };
    burn_styled(core, video, orig, main, style, on).await
}

/// 烧进画面：按视频转正以后的宽高写一份带样式的 ASS。`orig` 是双语时下面那行原文
pub async fn burn_styled(core: &Core, video: &Path, orig: Option<&[Cue]>, main: &[Cue], style: SubStyle, on: impl FnMut(f64)) -> Result<PathBuf> {
    if main.iter().all(|c| c.text.trim().is_empty()) {
        bail!(tr!("没有字幕内容，没法嵌进画面"));
    }
    let tools = core.toolbox();
    // 读不出画面大小：不猜（竖屏按横屏写会被压扁），照平常的 SRT 烧（双语是一句两行）
    let Some((w, h)) = crate::ffmpeg::display_size(&tools, video).await else {
        tracing::warn!("读不出 {} 的画面大小，字幕照 SRT 烧", video.display());
        let cues = match orig {
            Some(o) => pair_cues(o, main),
            None => main.to_vec(),
        };
        return burn(core, video, &cues, on).await;
    };
    tokio::fs::create_dir_all(&core.paths.work).await?;
    crate::tasks::sweep_scratch(&core.paths.work);
    let tmp = core.paths.work.join(format!("burn-{}.ass", crate::util::stamp()));
    let _tmp = crate::tasks::Scratch::new(&tmp);
    tokio::fs::write(&tmp, styled_ass(orig, main, w, h, style)).await?;
    crate::ffmpeg::burn_subtitles(&tools, video, &tmp, on).await
}

/// ASS 正文里的文字：换行写成 \N；花括号是样式标记、反斜杠是转义，原样放进去会被当成命令，换成全角的
fn ass_text(s: &str) -> String {
    s.trim().replace('\\', "＼").replace('{', "｛").replace('}', "｝").replace("\r\n", "\\N").replace('\n', "\\N")
}

/// ASS 的时间：0:00:00.00（百分之一秒）
fn ass_ts(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// 带样式的字幕 ASS（2026-11-30 双语，2026-12-17 改成「像 Apple 那种」、单语也用）：画布就是视频画面的大小（w×h），
/// 字号、边距、光晕都按短边算（1080 宽的竖屏和 1080p 横屏字一样大）。`main` 是主行（双语时是界面语言的译文，在上、半粗、白），
/// `orig` 是双语时下面那行原文（小一号、白色 85% 不透明）。两行之间垫一行很矮的空行，不挤在一起。
/// 一句一条事件：「主行\N{\rSub}…原文」，两行总在一起（分成两条事件时 libass 按碰撞摆，长句折行以后上下顺序会乱）。
/// 样式（[`SubStyle`]）：
/// - 半透明底：BorderStyle 4（libass 0.17 起：整条事件一块底，不是逐行的；逐行的 BorderStyle 3 两行接缝处叠出一道深色），
///   45% 不透明的近黑，边上略虚。更老的 libass 不认 4、当成描边画，成了一圈半透明的粗暗边，照样看得清
/// - 柔光：不要底板，描边换成半透明的暗边再虚化成一圈柔光，另加一点点阴影
///
/// 字体按各自的文字选（ffmpeg::cjk_font，issue #5 那次的做法），西文用系统自带的无衬线字体
pub fn styled_ass(orig: Option<&[Cue]>, main: &[Cue], w: u32, h: u32, style: SubStyle) -> String {
    let base = w.min(h).max(1) as f64;
    let px = |k: f64| (base * k).round().max(1.0);
    // 光晕、底板的边距这类按 720 的短边定的数，换算到这个画面
    let k720 = |x: f64| base * x / 720.0;
    let all = |c: &[Cue]| c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n");
    let mfont = crate::ffmpeg::cjk_font(&all(main)).unwrap_or(crate::ffmpeg::latin_font());
    let ofont = orig.map(|o| crate::ffmpeg::cjk_font(&all(o)).unwrap_or(crate::ffmpeg::latin_font())).unwrap_or(crate::ffmpeg::latin_font());
    let (msize, osize) = if orig.is_some() { (px(0.048), px(0.034)) } else { (px(0.052), px(0.034)) };
    let (ml, mv) = (((w as f64) * 0.08).round(), px(0.07));
    // 两种样式不一样的几项：底板 / 描边的颜色、BorderStyle、描边宽、阴影、虚化
    let (outline_c, back_c, border, outline, shadow, blur) = match style {
        SubStyle::Plate => ("&HFF000000", "&H8C141414", 4, k720(10.0), 0.0, k720(1.5)),
        SubStyle::Glow => ("&H70000000", "&H80000000", 1, k720(3.0), k720(1.0), k720(6.0)),
    };
    let mut s = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n\
[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
Style: Main,{mfont},{msize},&H00FFFFFF,&H00FFFFFF,{outline_c},{back_c},1,0,0,0,100,100,0.3,0,{border},{outline:.1},{shadow:.1},2,{ml},{ml},{mv},1\n\
Style: Sub,{ofont},{osize},&H26FFFFFF,&H26FFFFFF,{outline_c},{back_c},0,0,0,0,100,100,0.2,0,{border},{outline:.1},{shadow:.1},2,{ml},{ml},{mv},1\n\n\
[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n"
    );
    // \r 换样式时虚化也清掉了，每一段都要再写一次
    let fx = format!("\\blur{blur:.1}");
    let gap = (osize * 0.4).round().max(1.0);
    let empty: Vec<Cue> = vec![];
    let origs = orig.unwrap_or(&empty);
    for (i, m) in main.iter().enumerate() {
        let mt = ass_text(&one_line(&m.text));
        let ot = origs.get(i).map(|o| ass_text(&one_line(&o.text))).unwrap_or_default();
        let text = match (mt.is_empty(), ot.is_empty() || ot == mt) {
            (true, true) => continue,
            // 这一句没有译文：原文当主行
            (true, false) => format!("{{{fx}}}{ot}"),
            (false, true) => format!("{{{fx}}}{mt}"),
            (false, false) => format!("{{{fx}}}{mt}\\N{{\\rSub{fx}\\fs{gap}}} \\N{{\\rSub{fx}}}{ot}"),
        };
        s.push_str(&format!("Dialogue: 0,{},{},Main,,0,0,0,,{text}\n", ass_ts(m.start), ass_ts(m.end)));
    }
    s
}

/// 双语的 SRT / VTT / TXT：一句两行，译文在上、原文在下（原文和译文一样时只写一行）；TXT 每句之间空一行
pub fn render_pair(orig: &[Cue], trans: &[Cue], fmt: &str) -> Result<(String, &'static str)> {
    let both = pair_cues(orig, trans);
    if fmt.eq_ignore_ascii_case("txt") {
        return Ok((both.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n\n"), "txt"));
    }
    render(&both, fmt)
}

/// 原文、译文合成一句两行（这一句没有译文时只写原文，原文和译文一样时只写一行；两边都空的不要）
fn pair_cues(orig: &[Cue], trans: &[Cue]) -> Vec<Cue> {
    orig.iter()
        .zip(trans)
        .filter_map(|(o, t)| {
            let (ot, tt) = (o.text.trim(), t.text.trim());
            let text = match (tt.is_empty(), ot.is_empty() || ot == tt) {
                (true, true) => return None,
                (true, false) => ot.to_string(),
                (false, true) => tt.to_string(),
                (false, false) => format!("{tt}\n{ot}"),
            };
            Some(Cue { start: t.start, end: t.end, text })
        })
        .collect()
}

/// 字幕轨上标的语言（ISO 639-2）：MP4 / MOV 用 T 码（zho、deu、fra），MKV 用 B 码（chi、ger、fre）；认不出是 und
fn iso639_2(code: Option<&str>, mkv: bool) -> &'static str {
    let b = code.map(lang_base).unwrap_or_default();
    let (t, bib) = match b.as_str() {
        "zh" => ("zho", "chi"),
        "en" => ("eng", "eng"),
        "ja" => ("jpn", "jpn"),
        "ko" => ("kor", "kor"),
        "es" => ("spa", "spa"),
        "fr" => ("fra", "fre"),
        "de" => ("deu", "ger"),
        "pt" => ("por", "por"),
        "ru" => ("rus", "rus"),
        "it" => ("ita", "ita"),
        "ar" => ("ara", "ara"),
        "hi" => ("hin", "hin"),
        "vi" => ("vie", "vie"),
        "th" => ("tha", "tha"),
        "id" => ("ind", "ind"),
        "tr" => ("tur", "tur"),
        "nl" => ("nld", "dut"),
        "pl" => ("pol", "pol"),
        "uk" => ("ukr", "ukr"),
        "he" | "iw" => ("heb", "heb"),
        "sv" => ("swe", "swe"),
        "ms" => ("msa", "may"),
        _ => ("und", "und"),
    };
    if mkv {
        bib
    } else {
        t
    }
}

/// 字幕轨的名字（播放器的字幕菜单里显示）：语言代码 → 这门语言自己的叫法，认不出就用代码本身
fn track_title(code: Option<&str>) -> String {
    let b = code.map(lang_base).unwrap_or_default();
    let name = match b.as_str() {
        "zh" if code.is_some_and(|c| ui_lang_score(c, "zh-TW") == 3) => "繁體中文",
        "zh" => "中文",
        "en" => "English",
        "ja" => "日本語",
        "ko" => "한국어",
        "es" => "Español",
        "fr" => "Français",
        "de" => "Deutsch",
        "pt" => "Português",
        "ru" => "Русский",
        "it" => "Italiano",
        _ => return code.unwrap_or("").to_string(),
    };
    name.to_string()
}

/// 把字幕作为字幕轨放进视频（2026-12-17）：另存一份新视频，画面和声音照搬（不重新编码，几秒就好），原文件不动。
/// - MP4 / M4V / MOV：mov_text（QuickTime、iPhone、Apple TV、IINA、VLC 都认，苹果设备上按系统的字幕样式显示）
/// - MKV（还有 FLV、TS 这类装不了文字字幕的，出 MKV）：ASS，带选的样式（[`styled_ass`]），IINA、VLC、mpv 和 Captae 自己的播放器照样式显示；读不出画面大小时放 SRT
/// - WebM：WebVTT
///
/// 双语放两条：「译文 + 原文」一条（默认打开，语言标译文的）、原文一条；单语一条（默认打开）。原视频里原来的字幕轨不带过去
pub async fn embed_tracks(core: &Core, video: &Path, r: &SubResult, style: SubStyle, on: impl FnMut(f64)) -> Result<PathBuf> {
    if r.list.iter().all(|c| c.text.trim().is_empty()) {
        bail!(tr!("没有字幕内容，没法放进视频"));
    }
    let tools = core.toolbox();
    let ext = video.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let (out_ext, codec) = match ext.as_str() {
        "mp4" | "m4v" | "mov" => (ext.as_str(), "mov_text"),
        "webm" => ("webm", "webvtt"),
        _ => ("mkv", "ass"),
    };
    let mkv = out_ext == "mkv";
    let size = if mkv { crate::ffmpeg::display_size(&tools, video).await } else { None };
    // 每条轨：(文件内容, 扩展名, 语言代码, 名字)
    let mut tracks: Vec<(String, &str, Option<String>, String)> = vec![];
    let orig_lang = r.language.clone();
    match &r.pair {
        Some((orig, trans)) => {
            let both = format!("{} + {}", track_title(r.trans_lang.as_deref()), track_title(orig_lang.as_deref()));
            match size {
                Some((w, h)) => {
                    tracks.push((styled_ass(Some(orig), trans, w, h, style), "ass", r.trans_lang.clone(), both));
                    tracks.push((styled_ass(None, orig, w, h, style), "ass", orig_lang.clone(), track_title(orig_lang.as_deref())));
                }
                None => {
                    tracks.push((to_srt(&pair_cues(&flat(orig), &flat(trans))), "srt", r.trans_lang.clone(), both));
                    tracks.push((to_srt(&flat(orig)), "srt", orig_lang.clone(), track_title(orig_lang.as_deref())));
                }
            }
        }
        None => {
            let lang = r.trans_lang.clone().or(orig_lang);
            let list: Vec<Cue> = flat(&r.list).into_iter().filter(|c| !c.text.trim().is_empty()).collect();
            match size {
                Some((w, h)) => tracks.push((styled_ass(None, &list, w, h, style), "ass", lang.clone(), track_title(lang.as_deref()))),
                None => tracks.push((to_srt(&list), "srt", lang.clone(), track_title(lang.as_deref()))),
            }
        }
    }
    tokio::fs::create_dir_all(&core.paths.work).await?;
    crate::tasks::sweep_scratch(&core.paths.work);
    let stamp = crate::util::now_ms();
    let mut guards = vec![];
    let mut pre: Vec<String> = vec!["-i".into(), video.display().to_string()];
    for (k, (body, sext, _, _)) in tracks.iter().enumerate() {
        let p = core.paths.work.join(format!("embed-{stamp}-{k}.{sext}"));
        tokio::fs::write(&p, body).await?;
        pre.extend(["-i".into(), p.display().to_string()]);
        guards.push(crate::tasks::Scratch::new(&p));
    }
    // MKV 里照搬封面会变成一路普通的画面，只要第一路；MP4 的封面照样带着
    let mut mid: Vec<String> = ["-map", if mkv { "0:v:0" } else { "0:v" }, "-map", "0:a?"].map(String::from).to_vec();
    for k in 0..tracks.len() {
        mid.extend(["-map".into(), format!("{}:0", k + 1)]);
    }
    // 读不出画面大小时 MKV 里放的是 SRT
    let codec = if mkv && size.is_none() { "srt" } else { codec };
    mid.extend(["-c:v", "copy", "-c:a", "copy", "-c:s", codec].map(String::from));
    for (k, (_, _, lang, title)) in tracks.iter().enumerate() {
        let tag = format!("-metadata:s:s:{k}");
        mid.extend([tag.clone(), format!("language={}", iso639_2(lang.as_deref(), mkv)), tag.clone(), format!("title={title}"), tag, format!("handler_name={title}")]);
        mid.extend([format!("-disposition:s:{k}"), if k == 0 { "default".into() } else { "0".into() }]);
    }
    mid.extend(["-map_metadata", "0", "-map_chapters", "0"].map(String::from));
    if codec == "mov_text" {
        mid.extend(["-movflags".into(), "+faststart".into()]);
    }
    let info = crate::ffmpeg::probe(&tools, video).await?;
    let out = crate::ffmpeg::out_path(video, None, &format!(" {}", tr!("(字幕轨)§放进了字幕轨的视频的文件名后缀：「Sintel (字幕轨).mp4」")), out_ext);
    crate::ffmpeg::Job { tools: &tools, duration: info.duration, extra: vec![] }.run(&pre, &mid, &out, on).await?;
    Ok(out)
}

/// 把字幕烧进画面。不管导出的是 SRT、VTT 还是 TXT，都先写一份临时 SRT 给 ffmpeg 用。
pub async fn burn(core: &Core, video: &Path, cues: &[Cue], on: impl FnMut(f64)) -> Result<PathBuf> {
    if cues.is_empty() {
        bail!(tr!("没有字幕内容，没法嵌进画面"));
    }
    tokio::fs::create_dir_all(&core.paths.work).await?;
    crate::tasks::sweep_scratch(&core.paths.work);
    let tmp = core.paths.work.join(format!("burn-{}.srt", crate::util::stamp()));
    // 做完、出错、被取消都删
    let _tmp = crate::tasks::Scratch::new(&tmp);
    tokio::fs::write(&tmp, to_srt(cues)).await?;
    crate::ffmpeg::burn_subtitles(&core.toolbox(), video, &tmp, on).await
}

fn ts(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn to_srt(c: &[Cue]) -> String {
    c.iter().enumerate().map(|(i, c)| format!("{}\n{} --> {}\n{}\n\n", i + 1, ts(c.start, ','), ts(c.end, ','), c.text)).collect()
}

pub fn to_vtt(c: &[Cue]) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for c in c {
        s.push_str(&format!("{} --> {}\n{}\n\n", ts(c.start, '.'), ts(c.end, '.'), c.text));
    }
    s
}

pub fn to_txt(c: &[Cue]) -> String {
    c.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn parse_ts(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec) = match parts.len() {
        3 => (parts[0].parse::<f64>().ok()?, parts[1].parse::<f64>().ok()?, parts[2].parse::<f64>().ok()?),
        2 => (0.0, parts[0].parse::<f64>().ok()?, parts[1].parse::<f64>().ok()?),
        _ => return None,
    };
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// 读 SRT 或 VTT。
pub fn parse(text: &str) -> Vec<Cue> {
    let mut out = vec![];
    let norm = text.replace("\r\n", "\n");
    for block in norm.split("\n\n") {
        let lines: Vec<&str> = block.lines().filter(|l| !l.trim().is_empty()).collect();
        let Some(k) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let (a, b) = lines[k].split_once("-->").unwrap();
        let b = b.split_whitespace().next().unwrap_or("");
        let (Some(start), Some(end)) = (parse_ts(a), parse_ts(b)) else { continue };
        let text = lines[k + 1..].iter().map(|l| strip_tags(l)).collect::<Vec<_>>().join("\n");
        if text.trim().is_empty() {
            continue;
        }
        // YouTube 自动字幕会逐词滚动重复，去掉和上一条相同的
        if out.last().map(|c: &Cue| c.text == text).unwrap_or(false) {
            out.last_mut().unwrap().end = end;
            continue;
        }
        out.push(Cue { start, end, text });
    }
    out
}

fn strip_tags(s: &str) -> String {
    let mut o = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c {
            '<' => depth += 1,
            '>' if depth > 0 => depth -= 1,
            c if depth == 0 => o.push(c),
            _ => {}
        }
    }
    o.trim().to_string()
}

pub fn render(c: &[Cue], fmt: &str) -> Result<(String, &'static str)> {
    Ok(match fmt.to_ascii_lowercase().as_str() {
        "srt" => (to_srt(c), "srt"),
        "vtt" => (to_vtt(c), "vtt"),
        "txt" => (to_txt(c), "txt"),
        f => bail!(tr!("不支持的字幕格式 {format}", format = f)),
    })
}

/// 平台字幕。返回 (字幕, 语言)。
/// 先读字幕列表，只下要的那一条：原来一次要 `zh.*,en.*,ja.*`，YouTube 会把机翻出来的几十种语言一起下，常被 429 拦（2026-11-28 实测）。
/// `lang`：从字幕列表里选的完整代码（en-orig、zh-Hans）直接下那一条；短代码（zh、en）挑这门语言里人工字幕优先的那条；
/// 没给时人工字幕优先、界面语言优先，没有人工字幕用视频原语言的自动字幕。
pub async fn platform(core: &Core, url: &str, lang: Option<&str>, work: &Path) -> Result<(Vec<Cue>, String)> {
    if url.is_empty() {
        bail!(tr!("这个素材没有来源链接，没法下载网站字幕"));
    }
    let code = match lang {
        Some(l) if l.len() > 3 => l.to_string(),
        _ => {
            let list = tracks(core, url).await?;
            pick_track(&list, lang, crate::i18n::current().code()).map(|t| t.code.clone()).ok_or_else(|| anyhow!(tr!("这个视频在网站上没有字幕")))?
        }
    };
    let text = fetch_one(&core.toolbox(), url, &code, work, None).await?;
    let cues = parse(&text);
    if cues.is_empty() {
        bail!(tr!("网站字幕是空的"));
    }
    Ok((cues, code))
}

/// 给素材库里的一条素材下网站字幕：去掉过赞助片段的，时间挪到剪完以后的（sponsor.rs）
pub async fn platform_for(core: &Core, asset_id: i64, url: &str, lang: Option<&str>, work: &Path) -> Result<(Vec<Cue>, String)> {
    let (cues, code) = platform(core, url, lang, work).await?;
    let cues = crate::sponsor::fit_cues(core, asset_id, cues);
    if cues.is_empty() {
        bail!(tr!("网站字幕是空的"));
    }
    Ok((cues, code))
}

/// 从字幕列表里挑一条：`want` 给了短代码（zh、en）就只看这门语言；没给时先看界面语言 `ui`。人工字幕排在自动字幕前面（列表本来就是这个顺序）。
/// 语言按 `lang_base` 取（B 站 AI 字幕的 ai-zh 算 zh）
pub fn pick_track<'a>(list: &'a [Track], want: Option<&str>, ui: &str) -> Option<&'a Track> {
    let base = |c: &str| lang_base(c);
    match want {
        Some(w) => list.iter().find(|t| base(&t.code) == base(w)),
        // 人工的界面语言 → 人工的别的语言 → 自动生成的界面语言（B 站有 ai-zh、ai-en 两条 AI 字幕时）→ 第一条
        None => list
            .iter()
            .find(|t| !t.auto && base(&t.code) == base(ui))
            .or_else(|| list.iter().find(|t| !t.auto))
            .or_else(|| list.iter().find(|t| base(&t.code) == base(ui)))
            .or_else(|| list.first()),
    }
}

/// 网站字幕文件最大多少字节
const SUB_MAX: u64 = 32 << 20;

/// 只下网站上的这一条字幕（`code` 是字幕列表里的完整代码），返回字幕文件的内容。下载下来的文件在 `work` 里，读完、出错、被取消都删。
/// 碰到 429（太多请求）等 3 秒、8 秒各再试一次。`auth`：浏览器插件带来的登录状态（B 站的 CC、AI 字幕要登录）。
/// `tools`：网页给的地址要用带内网检查的那个工具箱（`Core::toolbox_for(true)`），字幕文件的地址是网页里写的，也要查
pub(crate) async fn fetch_one(tools: &crate::tools::Toolbox, url: &str, code: &str, work: &Path, auth: Option<&crate::login::Auth>) -> Result<String> {
    // 字幕代码当 yt-dlp 的参数用（它按正则匹配）：只认字母、数字、- 和 _
    if code.is_empty() || !code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!(tr!("不认识的字幕语言 {code}", code = code));
    }
    tokio::fs::create_dir_all(work).await?;
    let _work = crate::tasks::Scratch::new(work);
    let mut last = String::new();
    for wait in [0u64, 3, 8] {
        if wait > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        }
        let mut c = tools.command(Tool::YtDlp)?;
        // 临时 cookies 文件要活到 yt-dlp 退出
        let (extra, _cookies) = match auth {
            Some(a) if !a.is_empty() => a.ytdlp()?,
            _ => (vec![], None),
        };
        c.args(&extra)
            .args(["--skip-download", "--write-subs", "--write-auto-subs", "--no-playlist", "--sub-format", "vtt/srt/best", "--sub-langs", code, "-P"])
            .arg(work)
            .args(["-o", "sub.%(ext)s", "--"])
            .arg(url);
        let out = crate::tools::output(&mut c).await.context(tr!("下载网站字幕失败"))?;
        let mut rd = tokio::fs::read_dir(work).await?;
        while let Some(e) = rd.next_entry().await? {
            let n = e.file_name().to_string_lossy().to_string();
            let size = e.metadata().await.map(|m| m.len()).unwrap_or(0);
            if n.starts_with("sub.") && (n.ends_with(".vtt") || n.ends_with(".srt")) && size > 0 {
                // 几十小时的字幕也就几 MB。大得离谱的不读进内存（2026-12-08 安全扫描 F24）
                if size > SUB_MAX {
                    bail!(tr!("网站给的字幕文件太大（{size} MB），没有读", size = size / 1_048_576));
                }
                return Ok(tokio::fs::read_to_string(e.path()).await?);
            }
        }
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        // yt-dlp 碰到 429 只打一行 WARNING，照样正常退出，只是没有字幕文件
        if !err.contains("HTTP Error 429") {
            if !out.status.success() {
                return Err(anyhow::Error::new(crate::errors::classify(&err, url)));
            }
            bail!(tr!("这个视频在网站上没有这条字幕"));
        }
        last = err;
    }
    tracing::info!("下字幕一直被 429 拦：{}", last.lines().last().unwrap_or(""));
    bail!(tr!("网站一时不让下字幕（请求太多），过一会儿再试"))
}

/// 翻译字幕时的目标语言：界面语言的名字（和桌面端「翻译成」一样，简体中文写「中文」）
pub fn translate_target() -> &'static str {
    match crate::i18n::current().code() {
        "zh-CN" => "中文",
        "zh-TW" => "繁體中文",
        "ja" => "日本語",
        "ko" => "한국어",
        "de" => "Deutsch",
        "es" => "Español",
        "fr" => "Français",
        _ => "English",
    }
}

/// 浏览器插件菜单「字幕」那一节的一条：按网址只下网站上的这一条字幕（不下视频），转成 SRT 存下来。
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct UrlSubs {
    pub url: String,
    /// 字幕列表里的完整代码（en、zh-Hans、en-orig）
    pub code: String,
    /// 视频标题（文件名用）
    pub title: Option<String>,
    /// 下好以后翻译成界面语言（要在设置里填了「AI 模型」）
    pub translate: bool,
    /// 插件带来的登录状态（只给这一次用，不写进任务记录）
    pub cookies: Vec<crate::login::Cookie>,
    pub user_agent: Option<String>,
    /// 地址是网页给的（浏览器插件交来的，本机接口 `/v1/subs` 填；不从请求里读）：一律查内网地址
    #[serde(skip)]
    pub web: bool,
}

/// 按网址下一条字幕。这个视频已经在素材库里时：SRT 放在视频文件旁边，文字写进那条素材（全文检索搜得到）；
/// 不在时放到保存位置（设置里的保存位置，没设是「影片 › Captae」），文件名「视频标题.语言.srt」。
/// 返回 `{path, file, lang, cues, text, assetId}`，`text` 是纯文字稿（插件「复制文字」用，最多 20 万字）。
/// `on(进度, 现在在做什么)`：说明给人看，桌面端下载页那一行、插件卡片照着显示（原来界面按进度猜「下好原文是 30」，不翻译时快结束会闪「正在翻译字幕…」）
pub async fn from_url(core: &Core, o: UrlSubs, on: impl Fn(f64, &str)) -> Result<serde_json::Value> {
    if !o.url.starts_with("http") {
        bail!(tr!("链接不完整"));
    }
    // 内网地址：交给下载引擎之前查（网页给的地址一律查，别的按模式）
    let tools = core.toolbox_for(o.web || core.block_internal());
    crate::net::guard_url(&tools, &o.url).await?;
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("subs-url-{}", crate::util::stamp()));
    on(0.05, &tr!("正在下载字幕…"));
    // YouTube 先不带登录状态，网站说要登录、要验证时再带上试一次（和下载时的规矩一样）；别的网站带着
    let auth = if o.cookies.is_empty() { None } else { Some(crate::login::extension_auth(o.cookies.clone(), o.user_agent.clone(), &core.toolbox(), crate::login::auth_dir(&core.paths)).await) };
    let yt = crate::login::is_youtube(&o.url);
    let text = match fetch_one(&tools, &o.url, &o.code, &work, if yt { None } else { auth.as_ref() }).await {
        Err(e) if yt && auth.is_some() && crate::errors::failure_in(&e).is_some_and(|f| matches!(f.code, crate::errors::ErrorCode::NeedLogin | crate::errors::ErrorCode::NeedVerify)) => fetch_one(&tools, &o.url, &o.code, &work, auth.as_ref()).await?,
        r => r?,
    };
    let mut cues = parse(&text);
    if cues.is_empty() {
        bail!(tr!("网站字幕是空的"));
    }
    // 已经在素材库里的：字幕放在那个视频旁边，去掉过赞助片段的要对上它的时间
    let asset = core.lib.find_by_url(&o.url, true)?.filter(|a| a.kind == "video" && a.path.exists());
    if let Some(a) = &asset {
        cues = crate::sponsor::fit_cues(core, a.id, cues);
    }
    let mut lang = o.code.clone();
    let orig = (lang.clone(), cues.clone());
    if o.translate {
        on(0.3, &tr!("正在翻译字幕…"));
        cues = translate(core, &cues, translate_target(), |x| on(0.3 + 0.65 * x, &tr!("正在翻译字幕…"))).await?;
        lang = crate::i18n::current().code().to_string();
    }
    on(0.95, &tr!("正在保存字幕…"));
    let (dir, stem) = match &asset {
        Some(a) => (a.path.parent().map(Path::to_path_buf).unwrap_or_default(), a.path.file_stem().unwrap_or_default().to_string_lossy().to_string()),
        None => {
            let s = core.settings();
            let dir = Some(PathBuf::from(&s.save_dir)).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| core.paths.movies.clone());
            let title = o.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| tr!("字幕"));
            (dir, crate::util::safe_name(&title))
        }
    };
    tokio::fs::create_dir_all(&dir).await?;
    let (body, _) = render(&cues, "srt")?;
    // 文件名「标题.语言.srt」：标题按字节截过（safe_name），视频文件的名字也可能很长，拼上后缀以后整个名字再截一次（Linux 上单个文件名最多 255 字节）
    let lang_part = crate::util::safe_name(&lang);
    let out = crate::util::unique_path(dir.join(crate::util::fit_name(&stem, &format!(".{}.srt", crate::util::cut_bytes(&lang_part, 32)))));
    tokio::fs::write(&out, body).await?;
    let txt = to_txt(&cues);
    if let Some(a) = &asset {
        core.lib.set_transcript(a.id, &txt)?;
        // 逐句字幕：原文一份；翻译了的话译文另一份
        store_cues(core, a.id, &orig.0, "platform", &orig.1);
        if o.translate {
            store_cues(core, a.id, &lang, "translated", &cues);
        }
        core.emit(crate::model::Event::Library);
    }
    let short: String = txt.chars().take(200_000).collect();
    Ok(serde_json::json!({
        "path": out,
        "file": out.file_name().map(|n| n.to_string_lossy().to_string()),
        "lang": lang,
        "cues": cues.len(),
        "text": short,
        "assetId": asset.map(|a| a.id),
    }))
}

/// 本地识别。
pub async fn whisper(core: &Core, media: &Path, lang: Option<&str>, model: &str, mut on: impl FnMut(f64)) -> Result<(Vec<Cue>, String)> {
    // 模型还没下载：先带进度下完（占前 40%），不然识别会在 0% 停好几分钟
    let split = if core.whisper_model_ready(model) { 0.0 } else { 0.4 };
    if split > 0.0 {
        core.download_whisper_model(model, |d, t| on(split * (d / t).min(1.0))).await?;
    }
    let mut on = move |x: f64| on(split + (1.0 - split) * x);
    let tools = core.toolbox();
    let work = core.paths.work.join(format!("whisper-{}", crate::util::stamp()));
    tokio::fs::create_dir_all(&work).await?;
    // 转出来的音频（长视频有几百 MB）：识别完、出错、被取消都删
    let _work = crate::tasks::Scratch::new(&work);
    let wav = work.join("audio.wav");
    crate::ffmpeg::to_wav16k(&tools, media, &wav).await?;
    let script = core.paths.data.join("captae_whisper.py");
    if tokio::fs::read_to_string(&script).await.ok().as_deref() != Some(WHISPER_SCRIPT) {
        tokio::fs::write(&script, WHISPER_SCRIPT).await?;
    }
    let mut c = tools.command(Tool::Python)?;
    c.arg(&script).arg(&wav).args(["--model", model, "--models-dir"]).arg(core.paths.data.join("models"));
    if let Some(l) = lang {
        c.args(["--language", l]);
    }
    c.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    // tools::spawn：取消、超时时（整个 future 被丢掉）Python 和它起的子进程一起结束，不留在后台继续识别
    let mut child = crate::tools::spawn(&mut c).context(tr!("启动语音识别失败"))?;
    // stderr 一直读着：不读的话 Python 的警告多了会把管道写满、进程卡住；失败时拿最后几行说原因（原来只说「语音识别没有完成」）
    let errp = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut tail: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut r = BufReader::new(errp).lines();
        while let Ok(Some(l)) = r.next_line().await {
            if tail.len() >= 40 {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        tail.into_iter().collect::<Vec<_>>().join("\n")
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut cues = vec![];
    let mut language = lang.unwrap_or("").to_string();
    let mut err: Option<String> = None;
    while let Some(l) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
        match v["type"].as_str() {
            Some("segment") => cues.push(Cue { start: v["start"].as_f64().unwrap_or(0.0), end: v["end"].as_f64().unwrap_or(0.0), text: v["text"].as_str().unwrap_or("").to_string() }),
            Some("progress") => on(v["value"].as_f64().unwrap_or(0.0)),
            Some("done") => language = v["language"].as_str().unwrap_or("").to_string(),
            Some("error") => err = Some(v["message"].as_str().map(str::to_string).unwrap_or_else(|| tr!("识别失败"))),
            _ => {}
        }
    }
    let st = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    if let Some(e) = err {
        bail!(e);
    }
    if !st.success() {
        tracing::warn!("语音识别没有完成（{st}）：{}", stderr.trim());
        let mut why = stderr;
        // Windows 上缺微软 VC++ 运行库时 ctranslate2 建模型那一步直接崩（access violation），什么原因都不打印
        // （2026-11-30 Devin 的 Windows Server 2022 上实测）：再试一下 import onnxruntime，缺运行库时它会报 DLL load failed
        if cfg!(windows) && !why.contains("DLL load failed") {
            if let Ok(py) = tools.path(Tool::Python) {
                if let Some((_, e)) = crate::whisper_setup::import_check(&py).await {
                    why.push('\n');
                    why.push_str(&e);
                }
            }
        }
        bail!(crate::whisper_setup::whisper_failure(st.code(), &why));
    }
    on(1.0);
    Ok((cues, language))
}

/// 用设置里的「AI 模型」（OpenAI 兼容接口，llm.rs）逐批翻译，保持时间轴不变。`on`：翻完了多少（0 到 1，一批报一次）
pub async fn translate(core: &Core, cues: &[Cue], to: &str, on: impl FnMut(f64)) -> Result<Vec<Cue>> {
    let s = core.settings();
    if s.llm_base_url.trim().is_empty() {
        bail!(tr!("还没有设置 AI 模型，在设置里填一个 OpenAI 兼容的地址（本地 Ollama 也可以）"));
    }
    if s.llm_model.trim().is_empty() {
        bail!(tr!("还没有填 AI 模型的名字，在设置里填上（比如 deepseek-flash、qwen2.5）"));
    }
    let Some(llm) = crate::llm::Llm::from_settings(&s) else {
        bail!(tr!("还没有填 AI 模型的密钥，在设置里填上"));
    };
    // 「AI 模型」的地址是主人自己填的（常常就是本机的 Ollama）：不过内网地址检查
    translate_with(&core.http_trusted(), &llm, cues, to, on).await
}

pub use crate::llm::Llm;

/// 一批最多多少条。太多模型容易漏行，太少请求次数多。
const BATCH: usize = 40;

/// 解析模型回来的「编号<TAB>译文」。容忍「1. 译文」「1: 译文」「[1] 译文」和代码块包裹。
/// 本地的思考模型（Qwen、DeepSeek R1 这类）把想的过程写在 `<think>…</think>` 里一起回来，里面也常有编号，先去掉
pub fn parse_numbered(text: &str) -> std::collections::HashMap<usize, String> {
    let re = regex::Regex::new(r"^\s*\[?(\d+)\]?\s*(?:\t|[.:：、)）]\s*|\s+)(.*)$").unwrap();
    let mut map = std::collections::HashMap::new();
    let text = text.rsplit_once("</think>").map_or(text, |(_, t)| t);
    for l in text.lines() {
        if l.trim_start().starts_with("```") {
            continue;
        }
        if let Some(c) = re.captures(l) {
            let t = c[2].trim();
            if let (Ok(n), false) = (c[1].parse::<usize>(), t.is_empty()) {
                map.entry(n).or_insert_with(|| t.to_string());
            }
        }
    }
    map
}

/// 个别行漏了的保留原文；一整批一行译文都认不出来的再问一次，还不行就报错（原来整批照抄原文，看着是「翻译好了」，字幕其实没变）
pub async fn translate_with(http: &reqwest::Client, llm: &Llm, cues: &[Cue], to: &str, mut on: impl FnMut(f64)) -> Result<Vec<Cue>> {
    let mut out = Vec::with_capacity(cues.len());
    for chunk in cues.chunks(BATCH) {
        let numbered: String = chunk.iter().enumerate().map(|(i, c)| format!("{}\t{}\n", i + 1, c.text.replace('\n', " "))).collect();
        // 给模型看的提示词：只用英文，不跟界面语言（docs/I18N.md 第 1 节）
        let system = format!("You are a subtitle translator. Translate each subtitle line the user sends into {to}. Each line is in the form \"number<TAB>original text\". Reply in the same form, \"number<TAB>translation\", keeping the numbers and the number of lines unchanged. Don't merge or split lines, and don't output anything else.");
        let chat = crate::llm::Chat::new(system, vec![crate::llm::Part::Text(numbered)]);
        let mut map = parse_numbered(&crate::llm::chat(http, llm, &chat).await?.text);
        let usable = |m: &std::collections::HashMap<usize, String>| (1..=chunk.len()).any(|i| m.contains_key(&i));
        if !usable(&map) {
            map = parse_numbered(&crate::llm::chat(http, llm, &chat).await?.text);
            if !usable(&map) {
                bail!(tr!("AI 模型没有按要求回译文，换一个模型再试"));
            }
        }
        for (i, c) in chunk.iter().enumerate() {
            out.push(Cue { start: c.start, end: c.end, text: map.get(&(i + 1)).cloned().unwrap_or_else(|| c.text.clone()) });
        }
        on(out.len() as f64 / cues.len() as f64);
    }
    Ok(out)
}

/// 完整流程：取字幕 → 可选翻译 → 写文件 → 写回素材库。
pub async fn run(core: &Core, asset_id: i64, url: &str, media: &Path, o: &SubOpts, mut on: impl FnMut(f64)) -> Result<SubResult> {
    crate::tasks::sweep_scratch(&core.paths.work);
    let work = core.paths.work.join(format!("subs-{asset_id}-{}", crate::util::stamp()));
    let model = o.model.clone().unwrap_or_else(|| core.settings().whisper_model);
    // 要翻译时取原文占前一半，翻译占到四分之三（界面按百分比落在第几步，pages/library/model.ts 的 subSteps：两步取原文、一步翻译、一步导出）。
    // 原来取网站字幕、翻译都不报进度，长视频翻几分钟界面一直停在「读取网站字幕 0%」，看着像卡住了
    let half = if o.translate_to.is_some() { 0.5 } else { 1.0 };
    let mut first = |x: f64| on(x * half);
    let (cues, lang, source) = match o.source {
        Source::Platform => {
            first(0.5);
            let (c, l) = platform_for(core, asset_id, url, o.language.as_deref(), &work).await?;
            (c, l, "platform")
        }
        Source::Whisper => {
            let (c, l) = whisper(core, media, o.language.as_deref(), &model, &mut first).await?;
            (c, l, "faster-whisper")
        }
        Source::Auto => {
            // 网站上可能没有：先只报一点，改用识别时从这里接着往上走，不倒退
            first(0.05);
            match platform_for(core, asset_id, url, o.language.as_deref(), &work).await {
                Ok((c, l)) => (c, l, "platform"),
                Err(_) => {
                    let (c, l) = whisper(core, media, o.language.as_deref(), &model, |x| first(0.05 + 0.95 * x)).await?;
                    (c, l, "faster-whisper")
                }
            }
        }
    };
    first(1.0);
    // 逐句字幕（搜台词）：原文存一份；翻译了的话译文另存一份（语言是翻译的目标）
    store_cues(core, asset_id, &lang, if source == "platform" { "platform" } else { "whisper" }, &cues);
    let mut trans_lang = None;
    let (cues, pair) = match &o.translate_to {
        Some(to) => {
            let (t, tl) = second_language(core, asset_id, url, o.translate_track.as_deref(), &cues, to, &work, |x| on(0.5 + 0.25 * x)).await?;
            trans_lang = tl;
            store_cues(core, asset_id, to, "translated", &t);
            // 双语：文件里一句两行，烧进画面时用两种样式（pair）
            if o.bilingual {
                (pair_cues(&cues, &t), Some((cues, t)))
            } else {
                // 只要译文：网站上那条对不上的句子是空的，不要
                (t.into_iter().filter(|c| !c.text.trim().is_empty()).collect(), None)
            }
        }
        None => (cues, None),
    };
    let (body, ext) = match &pair {
        Some((orig, t)) => render_pair(orig, t, &o.format)?,
        None => render(&cues, &o.format)?,
    };
    // 语言代码来自 AI 助手的参数、识别结果：当文件名的一部分用，先清理（不许带 / \ 这类，免得写到别的目录去）
    let suffix = match &o.translate_to {
        // 双语：「视频.zh-en.srt」（译文、原文两种语言）
        Some(t) if pair.is_some() && !lang.is_empty() => format!(".{}", crate::util::cut_bytes(&crate::util::safe_name(&format!("{t}-{lang}")), 32)),
        Some(t) => format!(".{}", crate::util::cut_bytes(&crate::util::safe_name(t), 32)),
        None if !lang.is_empty() => format!(".{}", crate::util::cut_bytes(&crate::util::safe_name(&lang), 32)),
        None => String::new(),
    };
    let stem = media.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let out = crate::util::unique_path(media.with_file_name(crate::util::fit_name(&stem, &format!("{suffix}.{ext}"))));
    tokio::fs::write(&out, body).await?;
    // 文字稿（搜索、发给 AI、分类时附上的字幕开头）：双语时只放译文，不两种语言交替
    core.lib.set_transcript(asset_id, &to_txt(pair.as_ref().map(|p| &p.1[..]).unwrap_or(&cues)))?;
    core.emit(crate::model::Event::Library);
    Ok(SubResult { path: out, source, language: Some(lang).filter(|l| !l.is_empty()), cues: cues.len(), list: cues, pair, trans_lang })
}

/// 译文从哪来（2026-12-17）：给了 `track` 就下网站上的这一条、按时间对到原文上（[`align_to`]）；没给、或者下不成而设置里填了 AI 模型，
/// 用 AI 模型翻（下不成时任务说明里写一句）。回 (和原文一一对应的译文, 译文的语言代码)
async fn second_language(core: &Core, asset_id: i64, url: &str, track: Option<&str>, cues: &[Cue], to: &str, work: &Path, mut on: impl FnMut(f64)) -> Result<(Vec<Cue>, Option<String>)> {
    if let Some(code) = track {
        let got = async {
            if url.is_empty() {
                bail!(tr!("这个素材没有来源链接，没法下载网站字幕"));
            }
            let other = crate::sponsor::fit_cues(core, asset_id, parse(&fetch_one(&core.toolbox(), url, code, work, None).await?));
            let t = align_to(cues, &other);
            if t.iter().all(|c| c.text.trim().is_empty()) {
                bail!(tr!("网站上的这条字幕和原文的时间对不上"));
            }
            Ok(t)
        }
        .await;
        match got {
            Ok(t) => {
                on(1.0);
                return Ok((t, Some(lang_base(code))));
            }
            Err(e) if crate::llm::Llm::from_settings(&core.settings()).is_some() => {
                tracing::warn!("网站上的 {code} 字幕没下成，改用 AI 模型翻译：{e:#}");
                crate::tasks::note(tr!("网站上的译文没下成，改用 AI 模型翻译"));
            }
            Err(e) => return Err(e.context(tr!("没能下载网站上的译文（YouTube 自动翻译常常要过几分钟才能再下），可以过一会儿再试，或者在设置里填 AI 模型来翻译"))),
        }
    }
    Ok((translate(core, cues, to, on).await?, target_code(to)))
}

/// 逐句字幕写进素材库（搜台词用，library.rs 的 cues 表）。写不进去只记一行日志：字幕文件已经写好了，不因为这个算失败
pub fn store_cues(core: &Core, asset_id: i64, lang: &str, src: &str, cues: &[Cue]) {
    if let Err(e) = core.lib.set_cues(asset_id, lang, src, cues) {
        tracing::warn!("逐句字幕没写进素材库（素材 {asset_id}）：{e:#}");
    }
}

/// 搜台词时选的一句：哪条素材、这一句的起止（秒）
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LineCut {
    pub id: i64,
    pub start: f64,
    pub end: f64,
}

/// 剪出这一句 / 几句拼成一段（搜台词，2026-11-30）。每句前后各多留 1 秒；精确剪（重新编码）：句子只有几秒，按关键帧切会差好几秒。
/// 一句：剪出来放在原素材旁边（和「剪辑」一样）。几句：每句先剪进临时目录，再按给的先后拼成一条，放在第一句的素材旁边；
/// 拼接只支持视频（声音一句一句剪）。临时的片段做完就删。回结果文件
pub async fn cut_lines(core: &Core, lines: &[LineCut], mut on: impl FnMut(f64)) -> Result<PathBuf> {
    if lines.is_empty() {
        bail!(tr!("没有选句子"));
    }
    let tools = core.toolbox();
    let mut srcs = vec![];
    for l in lines {
        let a = core.lib.get(l.id)?.ok_or_else(|| anyhow!(tr!("找不到这个素材，可能已经从素材库里移除了")))?;
        if !a.exists {
            bail!(tr!("「{title}」的文件已经不在了", title = a.title));
        }
        if l.end <= l.start {
            bail!(tr!("结束时间要晚于开始时间"));
        }
        srcs.push((a, l.clone()));
    }
    let opts = |l: &LineCut| crate::ffmpeg::TrimOpts { start: (l.start - 1.0).max(0.0), end: l.end + 1.0, mute: false, precise: true, scale_height: None, bitrate_kbps: None, replace_audio: None, seek_ahead: 0.0 };
    if srcs.len() == 1 {
        let (a, l) = &srcs[0];
        return crate::ffmpeg::trim(&tools, &a.path, &opts(l), None, vec![], on).await;
    }
    if srcs.iter().any(|(a, _)| a.kind != "video") {
        bail!(tr!("拼成一段只支持视频；声音可以一句一句剪"));
    }
    let work = core.paths.work.join(format!("cut-lines-{}", crate::util::stamp()));
    tokio::fs::create_dir_all(&work).await?;
    // 任务被取消（future 被丢掉）时下面的 remove_dir_all 走不到：守卫离开作用域时删
    let _g = crate::tasks::Scratch::new(&work);
    let n = srcs.len() as f64;
    let res = async {
        let mut parts = vec![];
        for (k, (a, l)) in srcs.iter().enumerate() {
            let p = crate::ffmpeg::trim(&tools, &a.path, &opts(l), Some(&work), vec![], |x| on((k as f64 + x) / n * 0.7)).await?;
            parts.push(p);
        }
        let dir = srcs[0].0.path.parent().map(Path::to_path_buf).unwrap_or_else(|| core.paths.movies.clone());
        crate::ffmpeg::concat(&tools, &parts, Some(&dir), |x| on(0.7 + x * 0.3)).await
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&work).await;
    res
}

/// 旧素材回填逐句字幕（2026-11-30）：有文字稿、还没有逐句的素材，找它旁边已有的「名.语言.srt / .vtt」读进来。
/// 不联网、不跑识别；一次最多 limit 条；试过的记一笔（asset_cache 的 cues_backfill），找不到字幕文件的下次也不再找。回填了几条
pub async fn backfill_cues(core: &Core, limit: usize) -> usize {
    let list = match core.lib.without_cues(limit) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("逐句字幕回填：读素材库失败：{e:#}");
            return 0;
        }
    };
    let mut n = 0;
    for a in list {
        let _ = core.lib.cache_set(a.id, "cues_backfill", "1");
        let (Some(dir), Some(stem)) = (a.path.parent(), a.path.file_stem().map(|s| s.to_string_lossy().to_string())) else { continue };
        let Ok(mut rd) = tokio::fs::read_dir(dir).await else { continue };
        let mut found: Vec<(String, PathBuf)> = vec![];
        while let Ok(Some(e)) = rd.next_entry().await {
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if !(lower.ends_with(".srt") || lower.ends_with(".vtt")) || !name.starts_with(&format!("{stem}.")) {
                continue;
            }
            // 「名.语言.srt」里的语言；「名.srt」没有语言
            let mid = name.get(stem.len() + 1..name.len().saturating_sub(4)).unwrap_or("");
            // 「名.en (2).srt」（重名时的第二份）算 en；中间那段不像语言代码（「Ep.1.5.en.srt」配「Ep.1.mp4」）的不认
            let mid = mid.split(" (").next().unwrap_or("").trim();
            let looks_lang = mid.is_empty() || (mid.len() <= 16 && mid.split(['-', '_']).all(|p| !p.is_empty() && p.len() <= 8 && p.chars().all(|c| c.is_ascii_alphanumeric())) && mid.chars().next().is_some_and(|c| c.is_ascii_alphabetic()));
            if !looks_lang || found.iter().any(|(l, _)| l == mid) {
                continue;
            }
            found.push((mid.to_string(), e.path()));
        }
        found.sort();
        let mut any = false;
        for (lang, path) in found {
            let Ok(text) = tokio::fs::read_to_string(&path).await else { continue };
            let cues = parse(&text);
            if cues.is_empty() {
                continue;
            }
            store_cues(core, a.id, &lang, "file", &cues);
            any = true;
        }
        if any {
            n += 1;
        }
    }
    if n > 0 {
        tracing::info!("逐句字幕回填了 {n} 条素材");
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(a: f64, b: f64, t: &str) -> Cue {
        Cue { start: a, end: b, text: t.into() }
    }

    /// 双语的 SRT / TXT：一句两行，译文在上；原文和译文一样的只写一行
    #[test]
    fn bilingual_files() {
        let orig = [cue(1.0, 2.5, "The big rabbit wakes up."), cue(3.0, 4.0, "OK")];
        let trans = [cue(1.0, 2.5, "大兔子醒了。"), cue(3.0, 4.0, "OK")];
        let (srt, ext) = render_pair(&orig, &trans, "srt").unwrap();
        assert_eq!(ext, "srt");
        assert_eq!(srt, "1\n00:00:01,000 --> 00:00:02,500\n大兔子醒了。\nThe big rabbit wakes up.\n\n2\n00:00:03,000 --> 00:00:04,000\nOK\n\n");
        let (txt, _) = render_pair(&orig, &trans, "TXT").unwrap();
        assert_eq!(txt, "大兔子醒了。\nThe big rabbit wakes up.\n\nOK");
        assert!(render_pair(&orig, &trans, "vtt").unwrap().0.starts_with("WEBVTT\n\n00:00:01.000 --> 00:00:02.500\n大兔子醒了。\nThe big rabbit wakes up."));
    }

    /// 带样式的 ASS：画布是视频的宽高，字号按短边（竖屏 1080×1920 和横屏 1920×1080 字一样大），字体按各自的文字选，花括号、反斜杠不当成命令；
    /// 两种样式的底板 / 光晕；单语一行；这一句没有译文时原文当主行
    #[test]
    fn styled_ass_layout() {
        let orig = [cue(1.0, 2.5, "Hello {world}\\n"), cue(61.25, 62.0, "Bye"), cue(70.0, 71.0, "No translation here")];
        let trans = [cue(1.0, 2.5, "你好\n世界"), cue(61.25, 62.0, "再见"), cue(70.0, 71.0, "")];
        let land = styled_ass(Some(&orig), &trans, 1920, 1080, SubStyle::Plate);
        assert!(land.contains("PlayResX: 1920\nPlayResY: 1080"));
        let field = |s: &str, style: &str, n: usize| s.lines().find(|l| l.starts_with(&format!("Style: {style},"))).unwrap().split(',').nth(n).unwrap().to_string();
        assert_eq!((field(&land, "Main", 2), field(&land, "Sub", 2)), ("52".to_string(), "37".to_string()));
        let port = styled_ass(Some(&orig), &trans, 1080, 1920, SubStyle::Plate);
        assert!(port.contains("PlayResX: 1080\nPlayResY: 1920"));
        assert_eq!((field(&port, "Main", 2), field(&port, "Sub", 2)), ("52".to_string(), "37".to_string()));
        assert_eq!(field(&styled_ass(Some(&orig), &trans, 1280, 720, SubStyle::Plate), "Main", 2), "35");
        // 单语大一点
        assert_eq!(field(&styled_ass(None, &trans, 1920, 1080, SubStyle::Plate), "Main", 2), "56");
        // 半透明底：BorderStyle 4、底色在 BackColour；柔光：BorderStyle 1、半透明的暗边
        assert_eq!((field(&land, "Main", 15), field(&land, "Main", 6)), ("4".to_string(), "&H8C141414".to_string()));
        let glow = styled_ass(Some(&orig), &trans, 1920, 1080, SubStyle::Glow);
        assert_eq!((field(&glow, "Main", 15), field(&glow, "Main", 5)), ("1".to_string(), "&H70000000".to_string()));
        // 字体：译文是中文 → 中文字体；原文是英文 → 西文字体
        assert_eq!(Some(field(&land, "Main", 1).as_str()), crate::ffmpeg::cjk_font("你好"));
        assert_eq!(field(&land, "Sub", 1), crate::ffmpeg::latin_font());
        // 一句一条：主行（一句里自带的换行合成一行，让字幕库自己折）→ 一行很矮的空行 → 换成原文的样式 → 原文；每段都带虚化
        let ev: Vec<&str> = land.lines().filter(|l| l.starts_with("Dialogue:")).collect();
        assert_eq!(ev[0], "Dialogue: 0,0:00:01.00,0:00:02.50,Main,,0,0,0,,{\\blur2.2}你好世界\\N{\\rSub\\blur2.2\\fs15} \\N{\\rSub\\blur2.2}Hello ｛world｝＼n");
        assert_eq!(ev[2], "Dialogue: 0,0:01:10.00,0:01:11.00,Main,,0,0,0,,{\\blur2.2}No translation here", "没有译文：原文当主行");
        let mono = styled_ass(None, &trans[..2], 1920, 1080, SubStyle::Glow);
        assert_eq!(mono.lines().filter(|l| l.starts_with("Dialogue:")).nth(1).unwrap(), "Dialogue: 0,0:01:01.25,0:01:02.00,Main,,0,0,0,,{\\blur9.0}再见");
    }

    /// 网站上另一种语言的字幕按时间对到原文上：分句不一样时按中点归、相邻重复的不接、中日韩不加空格；片头的译者署名（离得远）不要
    #[test]
    fn align_other_track() {
        let base = [cue(12.6, 14.0, "So in college,"), cue(15.3, 16.9, "I was a government major,"), cue(16.9, 19.4, "which means I had to write a lot of papers.")];
        let other = [
            cue(0.0, 7.0, "翻译人员: Jade Liu"),
            cue(12.6, 14.0, "上大学那会儿，"),
            cue(15.3, 16.0, "我是学"),
            cue(16.0, 16.8, "政务专业的，"),
            cue(16.9, 19.4, "意味着我得写很多论文。"),
            cue(17.0, 19.4, "意味着我得写很多论文。"),
        ];
        let t = align_to(&base, &other);
        assert_eq!(t.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["上大学那会儿，", "我是学政务专业的，", "意味着我得写很多论文。"]);
        // 一句里自带的换行合成一行
        assert_eq!(align_to(&[cue(0.0, 3.0, "x")], &[cue(0.0, 3.0, "他们也许会像这样，\n把任务分摊开。")])[0].text, "他们也许会像这样，把任务分摊开。");
        assert_eq!(one_line("which means I had to write\na lot of papers."), "which means I had to write a lot of papers.");
        assert_eq!((t[1].start, t[1].end), (15.3, 16.9), "时间以原文为准");
        let en = align_to(&[cue(0.0, 3.0, "你好")], &[cue(0.0, 1.0, "Hello"), cue(1.0, 2.0, "there")]);
        assert_eq!(en[0].text, "Hello there");
        assert_eq!(align_to(&base, &[])[0].text, "");
        // 没有译文的那句：双语文件里只写原文，两边都空的不要
        let p = pair_cues(&[cue(0.0, 1.0, "A"), cue(1.0, 2.0, "")], &[cue(0.0, 1.0, ""), cue(1.0, 2.0, "")]);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].text, "A");
    }

    /// 真的网站字幕对一次（要给两个字幕文件：CAPTAE_TEST_SUB_BASE 原文、CAPTAE_TEST_SUB_OTHER 另一种语言；没给就跳过）。
    /// 打出对上了几句，CAPTAE_TEST_OUT 给了的话写一份双语 ASS（半透明底，1280×720）给人看
    #[test]
    fn align_real_tracks() {
        let (Ok(a), Ok(b)) = (std::env::var("CAPTAE_TEST_SUB_BASE"), std::env::var("CAPTAE_TEST_SUB_OTHER")) else { return eprintln!("skip: 没给 CAPTAE_TEST_SUB_BASE / CAPTAE_TEST_SUB_OTHER") };
        let base = parse(&std::fs::read_to_string(a).unwrap());
        let other = parse(&std::fs::read_to_string(b).unwrap());
        let t = align_to(&base, &other);
        let hit = t.iter().filter(|c| !c.text.trim().is_empty()).count();
        eprintln!("原文 {} 句，另一条 {} 句，对上 {hit} 句", base.len(), other.len());
        for (o, x) in base.iter().zip(&t).take(8) {
            eprintln!("{:>7.2} {} ｜ {}", o.start, o.text.replace('\n', " "), x.text.replace('\n', " "));
        }
        assert!(hit * 10 >= base.len() * 8, "对上的不到八成");
        if let Ok(o) = std::env::var("CAPTAE_TEST_OUT") {
            std::fs::create_dir_all(&o).unwrap();
            std::fs::write(Path::new(&o).join("real.ass"), styled_ass(Some(&base), &t, 1280, 720, SubStyle::Plate)).unwrap();
        }
    }

    /// 从头到尾真跑一次（联网；要给 CAPTAE_TEST_YT_URL，没给就跳过）：读字幕列表 → 原文用 CAPTAE_TEST_YT_BASE（默认 en）、
    /// 译文下网站上的 CAPTAE_TEST_YT_SECOND（默认 zh-CN）→ 双语 SRT → 放进一段本机做的视频的字幕轨。CAPTAE_TEST_OUT 给了的话把结果拷过去
    #[tokio::test]
    async fn bilingual_from_site_for_real() {
        let Ok(url) = std::env::var("CAPTAE_TEST_YT_URL") else { return eprintln!("skip: 没给 CAPTAE_TEST_YT_URL") };
        let base = std::env::var("CAPTAE_TEST_YT_BASE").unwrap_or_else(|_| "en".into());
        let second = std::env::var("CAPTAE_TEST_YT_SECOND").unwrap_or_else(|_| "zh-CN".into());
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let (tracks, auto) = tracks_full(&core, &url).await.unwrap();
        let opts = second_options(&tracks, &auto, "zh-CN", true);
        eprintln!("字幕 {} 条，YouTube 能自动翻译成 {} 种；译文能选：{:?}", tracks.len(), auto.len(), opts.iter().map(|o| format!("{} {}", o.code, o.kind)).collect::<Vec<_>>());
        let v = dir.path().join("v.mp4");
        assert!(std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=30:size=640x360:rate=25", "-f", "lavfi", "-i", "sine=d=30", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
            .arg(&v)
            .status()
            .unwrap()
            .success());
        let id = core.import_file(&v, None, None).await.unwrap();
        let o = SubOpts { source: Source::Platform, language: Some(base), translate_to: Some("中文".into()), bilingual: true, translate_track: Some(second), ..Default::default() };
        let r = run(&core, id, &url, &v, &o, |_| {}).await.unwrap();
        let (orig, trans) = r.pair.clone().unwrap();
        let hit = trans.iter().filter(|c| !c.text.trim().is_empty()).count();
        eprintln!("原文 {} 句，对上译文 {hit} 句，译文语言 {:?}；前三句：{:?}", orig.len(), r.trans_lang, r.list.iter().take(3).map(|c| c.text.replace('\n', " / ")).collect::<Vec<_>>());
        assert!(hit * 10 >= orig.len() * 8);
        let out = embed_tracks(&core, &v, &r, SubStyle::Plate, |_| {}).await.unwrap();
        if let Ok(o) = std::env::var("CAPTAE_TEST_OUT") {
            std::fs::create_dir_all(&o).unwrap();
            std::fs::copy(&out, Path::new(&o).join("bilingual-track.mp4")).unwrap();
            std::fs::copy(&r.path, Path::new(&o).join("bilingual.srt")).unwrap();
        }
    }

    /// 「译文从哪来」：界面语言的人工字幕在前（简体中文界面先简体），然后网站自动生成的，最后 YouTube 自动翻译（只取最对得上的一条）
    #[test]
    fn second_language_options() {
        let tr = |c: &str, auto: bool| Track { code: c.into(), name: c.into(), auto };
        let tracks = [tr("en", false), tr("zh-TW", false), tr("zh-CN", false), tr("ja", false), tr("en-orig", true)];
        let auto = ["zh-Hans".to_string(), "zh-Hant".into(), "zh-CN".into(), "fr".into()];
        let o = second_options(&tracks, &auto, "zh-CN", true);
        assert_eq!(o.iter().map(|x| (x.code.as_str(), x.kind)).collect::<Vec<_>>(), [("zh-CN", "track"), ("zh-TW", "track"), ("zh-Hans", "yt")]);
        let o = second_options(&tracks, &auto, "zh-TW", true);
        assert_eq!(o[0].code, "zh-TW");
        assert_eq!(o.last().unwrap().code, "zh-Hant");
        assert!(second_options(&tracks, &auto, "zh-CN", false).iter().all(|x| x.kind != "yt"), "不是 YouTube 不给自动翻译");
        // 自动翻译和人工字幕同一个代码：不列（按代码下到的是人工字幕）
        let o = second_options(&[tr("en", false), tr("zh-Hans", false)], &["zh-Hans".to_string()], "zh-CN", true);
        assert_eq!(o.iter().map(|x| x.kind).collect::<Vec<_>>(), ["track"]);
        assert_eq!(second_options(&tracks, &auto, "de", true), vec![]);
        // B 站的 AI 字幕算网站自动生成的
        assert_eq!(second_options(&[tr("ai-zh", true)], &[], "zh-CN", false)[0].kind, "auto");
        // 只有带 -orig 的（YouTube）才算自动翻译
        let v = serde_json::json!({"automatic_captions": {"en-orig": [{}], "en": [{}], "zh-Hans": [{}], "live_chat": [{}]}});
        let mut a = auto_translations_from_info(&v);
        a.sort();
        assert_eq!(a, ["en", "zh-Hans"]);
        assert!(auto_translations_from_info(&serde_json::json!({"automatic_captions": {"zh": [{}]}})).is_empty());
        assert_eq!(target_code("中文").as_deref(), Some("zh"));
        assert_eq!(target_code("Français").as_deref(), Some("fr"));
        assert_eq!(target_code("zh-Hans").as_deref(), Some("zh"));
        assert_eq!((iso639_2(Some("zh-Hans"), false), iso639_2(Some("zh-Hans"), true), iso639_2(Some("de"), true), iso639_2(None, false)), ("zho", "chi", "ger", "und"));
        assert_eq!(Embed::from_args(true, None), Some(Embed::Burn));
        assert_eq!(Embed::from_args(true, Some("track")), Some(Embed::Track));
        assert_eq!(Embed::from_args(false, None), None);
    }

    /// 放进字幕轨（本机有 ffmpeg 时真的放）：MP4 里两条 mov_text（双语那条默认打开、语言标 zho；原文那条 eng），画面没重新编码；
    /// MKV 里是带样式的 ASS；FLV 出 MKV
    #[tokio::test]
    async fn embed_soft_tracks() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let orig = vec![cue(0.2, 1.5, "The big rabbit wakes up."), cue(1.6, 2.8, "He stretches.")];
        let trans = vec![cue(0.2, 1.5, "大兔子醒了。"), cue(1.6, 2.8, "")];
        let r = SubResult {
            path: dir.path().join("x.srt"),
            source: "platform",
            language: Some("en".into()),
            cues: 2,
            list: pair_cues(&orig, &trans),
            pair: Some((orig.clone(), trans.clone())),
            trans_lang: Some("zh".into()),
        };
        let ffprobe_streams = |p: &Path| -> serde_json::Value {
            let o = std::process::Command::new("ffprobe").args(["-v", "error", "-print_format", "json", "-show_streams"]).arg(p).output().unwrap();
            serde_json::from_slice(&o.stdout).unwrap()
        };
        for (ext, vcodec, want_ext, scodec) in [("mp4", "libx264", "mp4", "mov_text"), ("mkv", "libx264", "mkv", "ass"), ("flv", "flv1", "mkv", "ass")] {
            let v = dir.path().join(format!("v.{ext}"));
            let mut c = std::process::Command::new("ffmpeg");
            c.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=d=3:size=320x180:rate=25", "-f", "lavfi", "-i", "sine=d=3"]);
            c.args(["-c:v", vcodec, "-c:a", if ext == "flv" { "mp3" } else { "aac" }, "-shortest"]).arg(&v);
            if !c.status().map(|s| s.success()).unwrap_or(false) {
                eprintln!("skip {ext}: 做不出测试视频");
                continue;
            }
            let out = embed_tracks(&core, &v, &r, SubStyle::Plate, |_| {}).await.unwrap();
            assert_eq!(out.extension().unwrap(), want_ext);
            let s = ffprobe_streams(&out);
            let subs: Vec<&serde_json::Value> = s["streams"].as_array().unwrap().iter().filter(|x| x["codec_type"] == "subtitle").collect();
            assert_eq!(subs.len(), 2, "{ext}: {s}");
            assert!(subs.iter().all(|x| x["codec_name"] == scodec), "{ext}: {s}");
            let lang = |x: &serde_json::Value| x["tags"]["language"].as_str().unwrap_or("").to_string();
            assert_eq!((lang(subs[0]), lang(subs[1])), if want_ext == "mkv" { ("chi".into(), "eng".into()) } else { ("zho".to_string(), "eng".to_string()) }, "{ext}");
            assert_eq!((subs[0]["disposition"]["default"].as_i64(), subs[1]["disposition"]["default"].as_i64()), (Some(1), Some(0)), "{ext}");
            let video = s["streams"].as_array().unwrap().iter().find(|x| x["codec_type"] == "video").unwrap();
            assert_eq!(video["codec_name"], if vcodec == "flv1" { "flv1" } else { "h264" }, "画面照搬");
        }
    }

    /// 竖屏视频（存成横的、带转 90 度的标记）：按转正以后的宽高
    #[test]
    fn display_size_rotation() {
        use serde_json::json;
        let f = |v: serde_json::Value| crate::ffmpeg::display_size_of_for_test(&v);
        assert_eq!(f(json!({"width": 1920, "height": 1080})), Some((1920, 1080)));
        assert_eq!(f(json!({"width": 1920, "height": 1080, "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]})), Some((1080, 1920)));
        assert_eq!(f(json!({"width": 1920, "height": 1080, "tags": {"rotate": "270"}})), Some((1080, 1920)));
        assert_eq!(f(json!({"width": 1920, "height": 1080, "side_data_list": [{"rotation": 180}]})), Some((1920, 1080)));
    }

    /// 真的烧一次双语字幕（要带 libass 的 ffmpeg：CAPTAE_TEST_FFMPEG=<路径>，比如装好的 Captae 里附带的；没给就跳过）。
    /// 横屏、竖屏各烧一帧，图存在 CAPTAE_TEST_OUT（给人看排版），没给就只核对做出来了
    #[tokio::test]
    async fn burn_bilingual_for_real() {
        let Ok(ff) = std::env::var("CAPTAE_TEST_FFMPEG") else { return eprintln!("skip: 没给 CAPTAE_TEST_FFMPEG") };
        let ffprobe = std::path::Path::new(&ff).with_file_name("ffprobe");
        let tools = crate::tools::Toolbox { overrides: vec![("ffmpeg".into(), ff.clone().into()), ("ffprobe".into(), ffprobe)], ..Default::default() };
        let dir = tempfile::tempdir().unwrap();
        let out_dir = std::env::var("CAPTAE_TEST_OUT").ok().map(std::path::PathBuf::from);
        let orig = [cue(0.0, 3.0, "The big rabbit crawls out of the hollow tree and takes a long stretch.")];
        let trans = [cue(0.0, 3.0, "大兔子从树洞里钻出来，伸了一个很长的懒腰。")];
        for (name, size, rotate) in [("land", "1920x1080", None), ("port", "1080x1920", None), ("rot", "1920x1080", Some("90"))] {
            let v = dir.path().join(format!("{name}.mp4"));
            let raw = dir.path().join(format!("{name}-raw.mp4"));
            assert!(std::process::Command::new(&ff)
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=d=1:size={size}"), "-pix_fmt", "yuv420p"])
                .arg(&raw)
                .status()
                .unwrap()
                .success());
            // 手机竖着拍的：存成横的，带「转 90 度」的显示矩阵（ffmpeg 7 起 rotate 标签不写进文件，要用 -display_rotation）
            let mut c = std::process::Command::new(&ff);
            c.args(["-hide_banner", "-loglevel", "error", "-y"]);
            if let Some(r) = rotate {
                c.args(["-display_rotation:v:0", r]);
            }
            assert!(c.arg("-i").arg(&raw).args(["-c", "copy"]).arg(&v).status().unwrap().success());
            let (w, h) = crate::ffmpeg::display_size(&tools, &v).await.unwrap();
            if rotate.is_some() {
                assert_eq!((w, h), (1080, 1920), "转 90 度的按转正以后的宽高");
            }
            for style in [SubStyle::Plate, SubStyle::Glow] {
                let ass = dir.path().join(format!("{name}-{style:?}.ass"));
                std::fs::write(&ass, styled_ass(Some(&orig), &trans, w, h, style)).unwrap();
                let burned = crate::ffmpeg::burn_subtitles(&tools, &v, &ass, |_| {}).await.unwrap();
                if let Some(o) = &out_dir {
                    std::fs::create_dir_all(o).unwrap();
                    let png = o.join(format!("bilingual-{name}-{style:?}.png"));
                    assert!(std::process::Command::new(&ff).args(["-hide_banner", "-loglevel", "error", "-y", "-ss", "0.5", "-i"]).arg(&burned).args(["-frames:v", "1"]).arg(&png).status().unwrap().success());
                    eprintln!("{name} {style:?}: {w}x{h} → {}", png.display());
                }
            }
        }
    }

    /// 剪出这一句、几句拼成一段（本机有 ffmpeg 时真的剪；没有就跳过）
    #[tokio::test]
    async fn cut_one_line_and_join_lines() {
        if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("没有 ffmpeg，跳过");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let mk = |name: &str, color: &str| {
            let p = dir.path().join(name);
            let ok = std::process::Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={color}:s=320x180:r=25:d=8"), "-f", "lavfi", "-i", "sine=f=440:d=8"])
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
                .arg(&p)
                .status()
                .unwrap()
                .success();
            assert!(ok);
            p
        };
        let a = mk("a.mp4", "red");
        let b = mk("b.mp4", "blue");
        let ia = core.lib.add(&crate::library::NewAsset { kind: "video".into(), title: "a".into(), path: a.clone(), ..Default::default() }).unwrap();
        let ib = core.lib.add(&crate::library::NewAsset { kind: "video".into(), title: "b".into(), path: b, ..Default::default() }).unwrap();
        let tools = core.toolbox();
        // 一句 2–3 秒：前后各多 1 秒，剪出 1–4 秒，放在原素材旁边
        let one = cut_lines(&core, &[LineCut { id: ia, start: 2.0, end: 3.0 }], |_| {}).await.unwrap();
        assert_eq!(one.parent(), a.parent());
        let d = crate::ffmpeg::probe(&tools, &one).await.unwrap().duration.unwrap_or(0.0);
        assert!((d - 3.0).abs() < 0.3, "一句剪出来 {d} 秒");
        // 两句拼成一段：3 + 3 秒，临时片段删掉
        let two = cut_lines(&core, &[LineCut { id: ib, start: 5.0, end: 6.0 }, LineCut { id: ia, start: 2.0, end: 3.0 }], |_| {}).await.unwrap();
        let d = crate::ffmpeg::probe(&tools, &two).await.unwrap().duration.unwrap_or(0.0);
        assert!((d - 6.0).abs() < 0.5, "两句拼起来 {d} 秒");
        assert!(std::fs::read_dir(&core.paths.work).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with("cut-lines-")));
        // 结束早于开始、找不到的素材：报错
        assert!(cut_lines(&core, &[LineCut { id: ia, start: 3.0, end: 2.0 }], |_| {}).await.is_err());
        assert!(cut_lines(&core, &[LineCut { id: 999, start: 1.0, end: 2.0 }], |_| {}).await.is_err());
    }

    /// 旧素材回填逐句字幕：旁边的「名.语言.srt」读进来；找不到字幕文件的也记一笔，下次不再找
    #[tokio::test]
    async fn backfill_from_sidecar_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let media = dir.path().join("clip.mp4");
        std::fs::write(&media, b"x").unwrap();
        std::fs::write(dir.path().join("clip.en.srt"), "1\n00:00:01,000 --> 00:00:02,500\nhello rabbit\n\n2\n00:00:05,000 --> 00:00:06,000\nbye\n").unwrap();
        std::fs::write(dir.path().join("clip-other.zh.srt"), "1\n00:00:01,000 --> 00:00:02,000\n别的文件\n").unwrap();
        // 重名时的第二份「名.en (2).srt」算 en、不再读一份；「名.1.5.en.srt」（别的视频）不认
        std::fs::write(dir.path().join("clip.en (2).srt"), "1\n00:00:01,000 --> 00:00:02,000\nduplicate\n").unwrap();
        std::fs::write(dir.path().join("clip.1.5.en.srt"), "1\n00:00:01,000 --> 00:00:02,000\nother episode\n").unwrap();
        let id = core.lib.add(&crate::library::NewAsset { kind: "video".into(), title: "clip".into(), path: media.clone(), ..Default::default() }).unwrap();
        core.lib.set_transcript(id, "hello rabbit bye").unwrap();
        // 「名.srt」（没有语言那一段）也认，语言是空的
        let plain = dir.path().join("plain.mp4");
        std::fs::write(&plain, b"x").unwrap();
        std::fs::write(dir.path().join("plain.srt"), "1\n00:00:03,000 --> 00:00:04,000\nplain line\n").unwrap();
        let id3 = core.lib.add(&crate::library::NewAsset { kind: "video".into(), title: "plain".into(), path: plain, ..Default::default() }).unwrap();
        core.lib.set_transcript(id3, "plain line").unwrap();
        let lonely = dir.path().join("lonely.mp4");
        std::fs::write(&lonely, b"x").unwrap();
        let id2 = core.lib.add(&crate::library::NewAsset { kind: "video".into(), title: "lonely".into(), path: lonely, ..Default::default() }).unwrap();
        core.lib.set_transcript(id2, "没有字幕文件").unwrap();
        assert_eq!(backfill_cues(&core, 10).await, 2);
        assert_eq!(core.lib.cues(id3, None).unwrap().1[0].text, "plain line");
        let (lang, cues) = core.lib.cues(id, None).unwrap();
        assert_eq!((lang.as_str(), cues.len(), cues[0].start, cues[0].end), ("en", 2, 1.0, 2.5));
        assert_eq!(core.lib.search_cues("rabbit", 3, 10).unwrap().total, 1);
        assert_eq!(core.lib.cue_langs(id).unwrap().len(), 1);
        assert_eq!(core.lib.search_cues("duplicate", 3, 10).unwrap().total + core.lib.search_cues("episode", 3, 10).unwrap().total, 0);
        // 别人的字幕文件（名字前缀不一样）不算；第二次什么都不做
        assert_eq!(core.lib.cues(id2, None).unwrap().1.len(), 0);
        assert_eq!(backfill_cues(&core, 10).await, 0);
        assert!(core.lib.without_cues(10).unwrap().is_empty());
    }

    /// 集成和收尾第 3 项：语音识别跑到一半取消，Python 和它起的子进程（faster-whisper 的工作进程）都要结束，转出来的音频也删掉
    #[tokio::test]
    async fn cancel_whisper_kills_python() {
        use crate::tools::testkit;
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        // 假的 ffmpeg：把输出文件（最后一个参数）写出来；假的 Python：起一个子进程，报一次进度，然后一直等
        let ff = testkit::fake(dir.path(), "ffmpeg", "for a; do last=\"$a\"; done\nprintf RIFF > \"$last\"", "[IO.File]::WriteAllText($args[-1], 'RIFF')");
        let pidf = dir.path().join("py.pid");
        let py = testkit::fake(
            dir.path(),
            "python3",
            &format!("echo '{{\"type\":\"progress\",\"value\":0.1}}'\n{}", testkit::sh_wait_child(&pidf)),
            &format!("[Console]::Out.WriteLine('{{\"type\":\"progress\",\"value\":0.1}}')\n[Console]::Out.Flush()\n{}", testkit::ps_wait_child(&pidf)),
        );
        let snap = paths.data.join("models/models--Systran--faster-whisper-small/snapshots/x");
        std::fs::create_dir_all(&snap).unwrap();
        std::fs::write(snap.join("model.bin"), b"x").unwrap();
        let media = dir.path().join("a.mp4");
        std::fs::write(&media, b"x").unwrap();
        let core = Core::open(crate::queue::Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ffmpegPath": ff.display().to_string(), "pythonPath": py.display().to_string()})).unwrap();
        let id = core.new_task_id();
        let c2 = core.clone();
        let task = tokio::spawn(async move {
            let c3 = c2.clone();
            c2.run_task_as(id, "subtitle", "测试".into(), None, |rep| async move { whisper(&c3, &media, None, "small", |p| rep.pct(p)).await.map(|_| serde_json::json!({})) }).await
        });
        let pids = testkit::read_pids(&pidf).await;
        assert!(std::fs::read_dir(&paths.work).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("whisper-")), "转出来的音频在 work/whisper-…");
        assert!(core.cancel_task(id));
        let r = task.await.unwrap();
        assert!(r.is_err(), "取消以后任务报 CANCELLED");
        for p in pids {
            assert!(testkit::gone(p).await, "取消以后 Python 或它的子进程（{p}）还在");
        }
        assert!(!std::fs::read_dir(&paths.work).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("whisper-")), "转出来的音频要删掉");
    }
    /// 插件菜单「字幕」那一条：任务自己说现在在做什么，不翻译的没有「正在翻译」（原来界面按进度猜，快结束时闪「正在翻译字幕…」，发版前审查第 8 项）；
    /// 中文长标题拼上「.语言.srt」也存得下（原来 360 字节，Linux、macOS 上都超过单个文件名的 255 字节，第 3 项）
    #[tokio::test]
    async fn url_subs_say_what_they_do() {
        use crate::tools::testkit;
        use std::sync::{Arc, Mutex};
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let out = dir.path().join("out");
        // 假的 yt-dlp：往 -P 给的文件夹里写一条字幕
        let yt = testkit::fake(
            dir.path(),
            "yt-dlp",
            "for a; do case \"$a\" in --list-impersonate-targets) exit 0;; esac; done\nprev=\"\"; for a; do if [ \"$prev\" = \"-P\" ]; then d=\"$a\"; fi; prev=\"$a\"; done\nprintf 'WEBVTT\\n\\n00:00:01.000 --> 00:00:02.000\\nhello\\n' > \"$d/sub.en.vtt\"",
            "if ($args -contains '--list-impersonate-targets') { exit 0 }\n$i = [Array]::IndexOf($args, '-P')\n[IO.File]::WriteAllText((Join-Path $args[$i + 1] 'sub.en.vtt'), \"WEBVTT`n`n00:00:01.000 --> 00:00:02.000`nhello`n\")",
        );
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        core.patch_settings(&serde_json::json!({"ytdlpPath": yt.display().to_string(), "proxyMode": "none", "saveDir": out.display().to_string()})).unwrap();
        let title = "中".repeat(130);
        let run = |translate: bool| {
            let core = core.clone();
            let title = title.clone();
            async move {
                let notes = Arc::new(Mutex::new(Vec::<String>::new()));
                let n2 = notes.clone();
                let o = UrlSubs { url: "https://example.com/v/1".into(), code: "en".into(), title: Some(title), translate, ..Default::default() };
                let r = from_url(&core, o, move |_, n| {
                    let mut v = n2.lock().unwrap();
                    if v.last().map(String::as_str) != Some(n) {
                        v.push(n.to_string());
                    }
                })
                .await;
                let v = notes.lock().unwrap().clone();
                (r, v)
            }
        };
        let (r, notes) = run(false).await;
        let r = r.unwrap();
        assert_eq!(notes, vec!["正在下载字幕…", "正在保存字幕…"]);
        let file = r["file"].as_str().unwrap().to_string();
        assert!(file.ends_with(".en.srt") && file.len() <= 255 && file.starts_with("中中中"), "{file}：{} 字节", file.len());
        assert!(out.join(&file).is_file());
        // 翻译：先下、再翻、再存（假的 AI 模型把每行都译成「你好」）
        let (url, _) = crate::llm::testkit::serve(Arc::new(|_: &serde_json::Value| (200, "1\t你好".to_string()))).await;
        core.patch_settings(&serde_json::json!({"llmBaseUrl": url, "llmModel": "m"})).unwrap();
        let (r, notes) = run(true).await;
        assert_eq!(notes, vec!["正在下载字幕…", "正在翻译字幕…", "正在保存字幕…"]);
        assert_eq!(r.unwrap()["text"], "你好");
    }
    /// 素材库「字幕」：取网站字幕再翻译，每一步都报进度（原来全程不报，界面停在「读取网站字幕 0%」）；
    /// 选了要密钥的服务、没填密钥：说缺密钥，不去问
    #[tokio::test]
    async fn library_subs_report_progress_while_translating() {
        use crate::tools::testkit;
        use std::sync::Arc;
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::config::Paths::portable(&dir.path().join("home"));
        paths.ensure().unwrap();
        let yt = testkit::fake(
            dir.path(),
            "yt-dlp",
            "for a; do case \"$a\" in --list-impersonate-targets) exit 0;; esac; done\nprev=\"\"; for a; do if [ \"$prev\" = \"-P\" ]; then d=\"$a\"; fi; prev=\"$a\"; done\nprintf 'WEBVTT\\n\\n00:00:01.000 --> 00:00:02.000\\nhello\\n' > \"$d/sub.en-US.vtt\"",
            "if ($args -contains '--list-impersonate-targets') { exit 0 }\n$i = [Array]::IndexOf($args, '-P')\n[IO.File]::WriteAllText((Join-Path $args[$i + 1] 'sub.en-US.vtt'), \"WEBVTT`n`n00:00:01.000 --> 00:00:02.000`nhello`n\")",
        );
        let core = Core::open(crate::queue::Options { paths, sidecar_dir: None, restore: false }).await.unwrap();
        let (url, _) = crate::llm::testkit::serve(Arc::new(|_: &serde_json::Value| (200, "1\t你好".to_string()))).await;
        core.patch_settings(&serde_json::json!({"ytdlpPath": yt.display().to_string(), "proxyMode": "none", "llmBaseUrl": url, "llmModel": "m"})).unwrap();
        let media = dir.path().join("v.mp4");
        let o = SubOpts { source: Source::Platform, language: Some("en-US".into()), translate_to: Some("中文".into()), ..Default::default() };
        let mut seen = vec![];
        let r = run(&core, 1, "https://example.com/v/1", &media, &o, |x| seen.push(x)).await.unwrap();
        assert_eq!(seen, vec![0.25, 0.5, 0.75]);
        assert_eq!(r.list[0].text, "你好");
        let auto = SubOpts { source: Source::Auto, ..o.clone() };
        let mut seen = vec![];
        run(&core, 1, "https://example.com/v/1", &media, &auto, |x| seen.push(x)).await.unwrap();
        assert_eq!(seen, vec![0.025, 0.5, 0.75], "先看网站有没有（AI 助手默认这样）也报进度");
        let mut seen = vec![];
        run(&core, 1, "https://example.com/v/1", &media, &SubOpts { translate_to: None, ..auto.clone() }, |x| seen.push(x)).await.unwrap();
        assert_eq!(seen, vec![0.05, 1.0], "不翻译时取到原文就走到导出");
        let track = SubOpts { translate_track: Some("en-US".into()), ..o.clone() };
        let mut seen = vec![];
        let r = run(&core, 1, "https://example.com/v/1", &media, &track, |x| seen.push(x)).await.unwrap();
        assert_eq!((seen, r.trans_lang.as_deref()), (vec![0.25, 0.5, 0.75], Some("en")), "译文用网站上的那条，下完也往前走");
        core.patch_settings(&serde_json::json!({"llmBaseUrl": "https://api.deepseek.com", "llmModel": "deepseek-flash"})).unwrap();
        let e = run(&core, 1, "https://example.com/v/1", &media, &o, |_| {}).await.unwrap_err().to_string();
        assert!(e.contains("密钥"), "{e}");
    }
    /// 素材库「生成字幕」没指定语言时挑哪一条：人工字幕、界面语言优先；短代码只看这门语言
    #[test]
    fn pick() {
        let t = |code: &str, auto: bool| Track { code: code.into(), name: code.into(), auto };
        let list = vec![t("en", false), t("zh-Hans", false), t("ja-orig", true)];
        assert_eq!(pick_track(&list, None, "zh-CN").unwrap().code, "zh-Hans");
        assert_eq!(pick_track(&list, None, "ko").unwrap().code, "en");
        assert_eq!(pick_track(&list, Some("ja"), "zh-CN").unwrap().code, "ja-orig");
        assert!(pick_track(&list, Some("fr"), "zh-CN").is_none());
        let auto = vec![t("ko-orig", true)];
        assert_eq!(pick_track(&auto, None, "zh-CN").unwrap().code, "ko-orig");
        assert!(pick_track(&[], None, "en").is_none());
    }

    #[test]
    fn roundtrip() {
        let c = vec![Cue { start: 107.0, end: 110.5, text: "What brings you to the land of the gatekeepers?".into() }, Cue { start: 3723.25, end: 3724.0, text: "A dragon.".into() }];
        let srt = to_srt(&c);
        assert!(srt.contains("00:01:47,000 --> 00:01:50,500"));
        assert!(srt.contains("01:02:03,250"));
        assert_eq!(parse(&srt), c);
        let vtt = to_vtt(&c);
        assert!(vtt.starts_with("WEBVTT"));
        assert_eq!(parse(&vtt), c);
        assert_eq!(to_txt(&c), "What brings you to the land of the gatekeepers?\nA dragon.");
    }
    #[test]
    fn youtube_auto() {
        let v = "WEBVTT\nKind: captions\n\n00:00:01.000 --> 00:00:02.000 align:start position:0%\nhello<00:00:01.500><c> world</c>\n\n00:00:02.000 --> 00:00:03.000\nhello world\n\n";
        let c = parse(v);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].text, "hello world");
        assert_eq!(c[0].end, 3.0);
    }
    #[test]
    fn site_tracks() {
        let v = serde_json::json!({
            "subtitles": {"en": [{"ext": "vtt", "name": "English"}], "de": [{"ext": "vtt", "name": "Deutsch"}], "live_chat": [{}]},
            "automatic_captions": {"en-orig": [{"ext": "vtt", "name": "English (Original)"}], "fr": [{"name": "French"}], "ja": [{}], "ko": [{}], "es": [{}], "it": [{}], "pt": [{}]}
        });
        let t = tracks_from_info(&v);
        // 人工字幕 de、en；自动字幕只列原始语言，而且英文已经有人工字幕，不再列
        assert_eq!(t.iter().map(|x| x.code.as_str()).collect::<Vec<_>>(), vec!["de", "en"]);
        assert!(t.iter().all(|x| !x.auto));
        let v = serde_json::json!({"automatic_captions": {"zh-Hans-orig": [{"name": "Chinese (Simplified) (Original)"}], "en": [{}], "de": [{}], "fr": [{}], "ja": [{}], "ko": [{}], "es": [{}]}});
        let t = tracks_from_info(&v);
        assert_eq!(t, vec![Track { code: "zh-Hans-orig".into(), name: "Chinese (Simplified)".into(), auto: true }]);
        assert!(tracks_from_info(&serde_json::json!({"title": "x"})).is_empty());
    }
    /// B 站的 AI 字幕：yt-dlp 给的代码是 ai-zh、ai-en（放在人工字幕里、没有名字），语言取成了「ai」：
    /// 插件里显示成「ai（ZH）」，排序、「翻译成」、挑哪一条都错（发版前审查第 4 项）。现在去掉 ai- 再取语言，算自动生成
    #[test]
    fn bilibili_ai_tracks() {
        let v = serde_json::json!({"subtitles": {"danmaku": [{"ext": "xml"}], "ai-zh": [{"ext": "srt"}], "ai-en": [{"ext": "srt"}], "zh-CN": [{"ext": "srt"}]}});
        let t = tracks_from_info(&v);
        // 人工的 CC 字幕在前，AI 字幕算自动生成，名字是去掉 ai- 的代码（界面再加「自动生成」），弹幕不算字幕
        assert_eq!(t, vec![
            Track { code: "zh-CN".into(), name: "zh-CN".into(), auto: false },
            Track { code: "ai-en".into(), name: "en".into(), auto: true },
            Track { code: "ai-zh".into(), name: "zh".into(), auto: true },
        ]);
        assert_eq!((lang_base("ai-zh"), lang_base("AI-en"), lang_base("zh-Hans"), lang_base("ai"), lang_base("en-orig")), ("zh".into(), "en".into(), "zh".into(), "ai".into(), "en".into()));
        // 界面是中文：有人工的中文 CC 时挑它；只有 AI 字幕时挑 ai-zh（原来语言取成「ai」，挑成了第一条）
        assert_eq!(pick_track(&t, None, "zh-CN").unwrap().code, "zh-CN");
        let ai = tracks_from_info(&serde_json::json!({"subtitles": {"ai-en": [{}], "ai-zh": [{}]}}));
        assert_eq!(pick_track(&ai, None, "zh-CN").unwrap().code, "ai-zh", "都是自动生成时界面语言那条优先");
        assert_eq!(pick_track(&ai, None, "ko").unwrap().code, "ai-en", "都对不上界面语言时照列表顺序取第一条");
        assert_eq!(pick_track(&ai, Some("zh"), "en").unwrap().code, "ai-zh");
        assert_eq!(pick_track(&ai, Some("en"), "zh-CN").unwrap().code, "ai-en");
    }
    #[test]
    fn numbered() {
        let m = parse_numbered("```\n1\t你好\n2. 世界\n3：第三行\n[4] 四\n5 五\n6\t\n```");
        assert_eq!(m[&1], "你好");
        assert_eq!(m[&2], "世界");
        assert_eq!(m[&3], "第三行");
        assert_eq!(m[&4], "四");
        assert_eq!(m[&5], "五");
        assert!(!m.contains_key(&6));
    }
    #[test]
    fn endpoint() {
        let l = |u: &str| Llm { base_url: u.into(), model: "m".into(), api_key: String::new() }.endpoint();
        assert_eq!(l("https://api.openai.com/v1/"), "https://api.openai.com/v1/chat/completions");
        assert_eq!(l("http://x/v1/chat/completions"), "http://x/v1/chat/completions");
    }

    /// 本机起一个假的 OpenAI 兼容接口：按「编号<TAB>原文」回「编号<TAB>[译]原文」，
    /// 检查分批、鉴权头、时间轴不变，以及漏行时保留原文。
    #[tokio::test]
    async fn translate_mock_server() {
        use axum::{extract::State, http::HeaderMap, routing::post, Json, Router};
        use std::sync::{Arc, Mutex};
        type Seen = Arc<Mutex<Vec<(Option<String>, String, usize)>>>;
        async fn chat(State(seen): State<Seen>, h: HeaderMap, Json(v): Json<serde_json::Value>) -> Json<serde_json::Value> {
            let user = v["messages"][1]["content"].as_str().unwrap_or("").to_string();
            let lines: Vec<&str> = user.lines().collect();
            seen.lock().unwrap().push((h.get("authorization").map(|x| x.to_str().unwrap().to_string()), v["model"].as_str().unwrap().to_string(), lines.len()));
            // 故意漏掉编号 3 的那一行
            let reply: String = lines.iter().filter_map(|l| l.split_once('\t')).filter(|(n, _)| *n != "3").map(|(n, t)| format!("{n}\t[译]{t}\n")).collect();
            Json(serde_json::json!({"choices": [{"message": {"role": "assistant", "content": reply}}]}))
        }
        let seen: Seen = Default::default();
        let app = Router::new().route("/v1/chat/completions", post(chat)).with_state(seen.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let cues: Vec<Cue> = (0..45).map(|i| Cue { start: i as f64, end: i as f64 + 0.8, text: format!("line {i}\nsecond") }).collect();
        let llm = Llm { base_url: format!("http://127.0.0.1:{port}/v1"), model: "test-model".into(), api_key: "sk-test".into() };
        let out = {
            let mut seen = vec![];
            let r = translate_with(&reqwest::Client::new(), &llm, &cues, "中文", |x| seen.push((x * 45.0).round() as u32)).await.unwrap();
            assert_eq!(seen, vec![40, 45], "一批报一次进度");
            r
        };
        assert_eq!(out.len(), 45);
        assert_eq!(out[0].text, "[译]line 0 second");
        assert_eq!((out[44].start, out[44].end), (44.0, 44.8));
        assert_eq!(out[44].text, "[译]line 44 second");
        // 漏掉的行保留原文（每批的第 3 行）
        assert_eq!(out[2].text, "line 2\nsecond");
        assert_eq!(out[42].text, "line 42\nsecond");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0], (Some("Bearer sk-test".into()), "test-model".into(), 40));
        assert_eq!(seen[1].2, 5);
        // 服务报错时给出人话
        let bad = Llm { base_url: format!("http://127.0.0.1:{port}/nope"), model: "m".into(), api_key: String::new() };
        let e = translate_with(&reqwest::Client::new(), &bad, &cues[..1], "中文", |_| {}).await.unwrap_err().to_string();
        assert!(e.contains("404"), "{e}");
    }

    /// 模型一行译文都没回：再问一次，还是没有就报错，不把原文当译文交出去；第二次回对了照常用。思考的过程不当译文
    #[tokio::test]
    async fn translate_says_when_the_model_does_not() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        let http = reqwest::Client::new();
        let cues = [cue(0.0, 1.0, "hello"), cue(1.0, 2.0, "bye")];
        let (url, seen) = crate::llm::testkit::serve(Arc::new(|_: &serde_json::Value| (200, "Sorry, I can't help with that.".to_string()))).await;
        let llm = |url: String| Llm { base_url: url, model: "m".into(), api_key: String::new() };
        let e = translate_with(&http, &llm(url), &cues, "中文", |_| {}).await.unwrap_err().to_string();
        assert!(e.contains("没有按要求回译文"), "{e}");
        assert_eq!(seen.lock().unwrap().len(), 2);
        let n = AtomicUsize::new(0);
        let (url, _) = crate::llm::testkit::serve(Arc::new(move |_: &serde_json::Value| {
            (200, if n.fetch_add(1, Ordering::SeqCst) == 0 { "ok".into() } else { "<think>\n1. hello is a greeting\n</think>\n1\t你好\n2\t再见".to_string() })
        }))
        .await;
        let out = translate_with(&http, &llm(url), &cues, "中文", |_| {}).await.unwrap();
        assert_eq!(out.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), vec!["你好", "再见"]);
    }
}
