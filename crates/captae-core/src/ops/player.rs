//! 桌面端播放器（libmpv）里和 Tauri、和 mpv 都无关的那部分：打开前按素材查路径、能不能放，Captae 生成的字幕写成外挂字幕文件，
//! 轨道在界面上的叫法，截下来的一帧放在哪、怎么进素材库。
//!
//! 原生画面层和对 mpv 的调用在桌面端（`apps/desktop/src-tauri/src/player/`）。这几条命令（`player_open`、`player_shot` 等）只有桌面端有，
//! 不进 HTTP 接口：网页版用浏览器的 `<video>`（`crates/captae-api/src/table.rs` 的 `ELSEWHERE`）。

use super::asset_path;
use crate::library::Asset;
use crate::{tr, Core};
use anyhow::{bail, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 要播放的一条素材
#[derive(Debug, Clone)]
pub struct Source {
    pub asset: Asset,
    pub path: PathBuf,
    /// video：有画面；audio：纯音频（没有原生画面层，只出声音，界面上是波形）
    pub kind: &'static str,
    /// Captae 生成的字幕（语音识别的、从网站下的、翻译的），写成 SRT 以后给 mpv 当外挂字幕
    pub ext_subs: Vec<ExtSub>,
}

/// 一条外挂字幕
#[derive(Debug, Clone)]
pub struct ExtSub {
    /// 语言代码（`zh`、`en`、`zh-Hans`）
    pub lang: String,
    pub path: PathBuf,
}

/// 界面上的一条字幕轨（`apps/desktop/src/pages/library/player/model.ts` 的 `SubTrack`）
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SubTrack {
    pub id: i64,
    /// embedded：文件里内嵌的；captae：Captae 生成的
    pub source: &'static str,
    /// 按当前语言写好的名字（「英文」「中文」）
    pub lang: String,
}

/// 界面上的一条音轨
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AudioTrack {
    pub id: i64,
    /// 写好的一句（「英语 · 立体声」）
    pub label: String,
}

/// 外挂字幕文件放的地方：`<数据目录>/work/player/`，每次打开一条素材时把上一条的清掉
fn sub_dir(core: &Core) -> PathBuf {
    core.paths.work.join("player")
}

/// `player_open` 的第一步：这条素材放不放得了、文件在哪、有哪些 Captae 生成的字幕。
/// 只认视频和声音；文件不在了、别的类型（图片、网页、整站）报错，界面走「这台电脑上没法在这里播放」
pub fn source(core: &Core, id: i64) -> Result<Source> {
    let (a, path) = asset_path(core, id)?;
    let kind = match a.kind.as_str() {
        "video" => "video",
        "audio" => "audio",
        _ => bail!(tr!("这种素材不能在这里播放")),
    };
    let dir = sub_dir(core);
    // 上一条素材留下的字幕文件清掉（就这一个目录里的 .srt，别的不碰）
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for f in rd.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "srt") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let mut ext_subs = vec![];
    for (lang, _src, n) in core.lib.cue_langs(id)? {
        if n == 0 {
            continue;
        }
        let (_, cues) = core.lib.cues(id, Some(&lang))?;
        if cues.is_empty() {
            continue;
        }
        std::fs::create_dir_all(&dir)?;
        let safe: String = lang.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let p = dir.join(format!("{id}-{}.srt", if safe.is_empty() { "und" } else { &safe }));
        std::fs::write(&p, crate::subtitle::to_srt(&cues))?;
        ext_subs.push(ExtSub { lang, path: p });
    }
    Ok(Source { asset: a, path, kind, ext_subs })
}

/// 字幕的语言在界面上的叫法（「英文」「中文」）。认的是 ISO 639 的两个字母、三个字母的代码，带地区的（`zh-Hans`、`pt-BR`）按前半截算；
/// 认不出的原样给（大写），空的、`und` 给「未知语言」
pub fn sub_lang_label(code: &str) -> String {
    let base = crate::subtitle::lang_base(code);
    match base.as_str() {
        "zh" | "zho" | "chi" | "cmn" => tr!("中文"),
        "yue" => tr!("粤语"),
        "en" | "eng" => tr!("英文"),
        "ja" | "jpn" => tr!("日文"),
        "ko" | "kor" => tr!("韩文"),
        "fr" | "fra" | "fre" => tr!("法文"),
        "de" | "deu" | "ger" => tr!("德文"),
        "es" | "spa" => tr!("西班牙文"),
        "pt" | "por" => tr!("葡萄牙文"),
        "it" | "ita" => tr!("意大利文"),
        "ru" | "rus" => tr!("俄文"),
        "ar" | "ara" => tr!("阿拉伯文"),
        "hi" | "hin" => tr!("印地文"),
        "th" | "tha" => tr!("泰文"),
        "vi" | "vie" => tr!("越南文"),
        "id" | "ind" => tr!("印尼文"),
        "tr" | "tur" => tr!("土耳其文"),
        "nl" | "nld" | "dut" => tr!("荷兰文"),
        "" | "und" | "unk" => tr!("未知语言"),
        _ => code.to_ascii_uppercase(),
    }
}

/// 音轨的语言在界面上的叫法（「英语」「日语」）；认不出的原样给（大写），不知道的给空
fn audio_lang_label(code: &str) -> String {
    let base = crate::subtitle::lang_base(code);
    match base.as_str() {
        "zh" | "zho" | "chi" | "cmn" => tr!("中文"),
        "yue" => tr!("粤语"),
        "en" | "eng" => tr!("英语"),
        "ja" | "jpn" => tr!("日语"),
        "ko" | "kor" => tr!("韩语"),
        "fr" | "fra" | "fre" => tr!("法语"),
        "de" | "deu" | "ger" => tr!("德语"),
        "es" | "spa" => tr!("西班牙语"),
        "pt" | "por" => tr!("葡萄牙语"),
        "it" | "ita" => tr!("意大利语"),
        "ru" | "rus" => tr!("俄语"),
        "ar" | "ara" => tr!("阿拉伯语"),
        "hi" | "hin" => tr!("印地语"),
        "th" | "tha" => tr!("泰语"),
        "vi" | "vie" => tr!("越南语"),
        "id" | "ind" => tr!("印尼语"),
        "tr" | "tur" => tr!("土耳其语"),
        "nl" | "nld" | "dut" => tr!("荷兰语"),
        "" | "und" | "unk" => String::new(),
        _ => code.to_ascii_uppercase(),
    }
}

/// 声道数的叫法
fn channels_label(n: u32) -> String {
    match n {
        0 => String::new(),
        1 => tr!("单声道"),
        2 => tr!("立体声"),
        6 => tr!("5.1 环绕声"),
        8 => tr!("7.1 环绕声"),
        n => tr!("{n} 声道", n = n),
    }
}

/// 音轨在菜单里的那一句：「英语 · 立体声」。文件里给这条音轨起了名字（「导演评论」）的放最前面；什么都不知道时是「音轨 2」。
/// 名字要是只是把语言、声道又说了一遍（「立体声」「5.1 环绕」「English」这种很常见），就不放：不然是「立体声 · 英语 · 立体声」
pub fn audio_label(n: i64, lang: Option<&str>, title: Option<&str>, channels: Option<u32>) -> String {
    let mut parts: Vec<String> = vec![];
    let l = audio_lang_label(lang.unwrap_or(""));
    if !l.is_empty() {
        parts.push(l);
    }
    let c = channels_label(channels.unwrap_or(0));
    if !c.is_empty() {
        parts.push(c);
    }
    if let Some(t) = title.map(str::trim).filter(|t| !t.is_empty()) {
        let low = t.to_lowercase();
        let code = lang.map(crate::subtitle::lang_base).unwrap_or_default();
        let echoes = parts.iter().any(|p| {
            let p = p.to_lowercase();
            p.contains(&low) || low.contains(&p)
        }) || (!code.is_empty() && english_name(&code).is_some_and(|e| e == low))
            || matches!(low.as_str(), "stereo" | "mono" | "surround" | "5.1" | "7.1" | "5.1 surround" | "7.1 surround");
        if !echoes {
            parts.insert(0, t.to_string());
        }
    }
    if parts.is_empty() {
        return tr!("音轨 {n}", n = n);
    }
    parts.join(" · ")
}

/// 几种常见语言的英文名（小写）：音轨的名字常常就写的是它
fn english_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "zh" | "zho" | "chi" | "cmn" => "chinese",
        "en" | "eng" => "english",
        "ja" | "jpn" => "japanese",
        "ko" | "kor" => "korean",
        "fr" | "fra" | "fre" => "french",
        "de" | "deu" | "ger" => "german",
        "es" | "spa" => "spanish",
        "pt" | "por" => "portuguese",
        "it" | "ita" => "italian",
        "ru" | "rus" => "russian",
        _ => return None,
    })
}

/// 截下来的一帧存到哪：图片的保存位置（图片 › Captae）里，名字是「原文件名 分.秒.png」，重名就加序号。
/// 存 PNG：不损失画质，mpv 写 PNG 用的是它带的 ffmpeg，不用另外带 JPEG 的库
pub fn shot_path(core: &Core, a: &Asset, at: f64) -> PathBuf {
    let sec = at.max(0.0).floor() as u64;
    let stamp = format!(" {}.{:02}", sec / 60, sec % 60);
    crate::ffmpeg::out_path(&a.path, Some(core.paths.dir_for_kind("image")), &stamp, "png")
}

/// `player_shot` 的最后一步：截好的那张图放进素材库、挂在原素材下面，回 `{path, assetId}`
pub async fn shot_done(core: &Core, id: i64, file: &Path) -> Result<Value> {
    if !file.is_file() {
        bail!(tr!("这一帧没有存下来"));
    }
    let nid = core.import_file(file, Some(id), None).await?;
    Ok(json!({"path": file, "assetId": nid}))
}
