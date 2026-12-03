//! 局域网里的手机（`captae-remote`，以及 `captae-api` 的 `Lan` 入口）能带什么、看到什么。
//!
//! 手机配对以后拿到的是一张长期有效的令牌，所以它能做的事比电脑上的界面少：加任务只认链接和几个选项，
//! 看到的任务和素材里没有电脑上的文件路径（文件、封面按素材编号另外取）。两处入口用同一套规则，写在这里。

use crate::library::Asset;
use crate::model::{AddRequest, Job};
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// 手机发来的链接：去掉两头的空白，只认 http / https，最长 4096 个字符
pub fn clean_url(url: &str) -> Result<String> {
    let url = url.trim();
    let ok = url.len() <= 4096 && url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"));
    if !ok {
        return Err(anyhow!(tr!("链接好像不完整，检查一下是不是少复制了开头的 https://")));
    }
    Ok(url.to_string())
}

/// 手机加任务能带的字段。保存位置、yt-dlp / ffmpeg 参数、请求头、cookies 这些一律不认
pub const ADD_FIELDS: &[&str] = &["url", "quality", "format", "audio_only", "preset"];

/// 手机加任务：只认链接、清晰度、格式、只要声音、预设名。来源记成 `remote:<手机名>`，桌面端写「来自 iPhone」
pub fn add_request(url: &str, quality: Option<String>, format: Option<String>, audio_only: bool, preset: Option<String>, phone: &str) -> Result<AddRequest> {
    Ok(AddRequest { url: clean_url(url)?, quality, format, audio_only, preset, origin: Some(format!("remote:{phone}")), ..Default::default() })
}

/// 任务给手机看的样子：去掉电脑上的文件路径、录直播的中间目录、本机的封面文件路径
pub fn job_json(j: &Job) -> Value {
    let mut v = serde_json::to_value(j).unwrap_or_default();
    strip_job(&mut v);
    v
}

/// 同 [`job_json`]，对已经变成 JSON 的任务做
pub fn strip_job(v: &mut Value) {
    if let Some(o) = v.as_object_mut() {
        o.remove("path");
        if let Some(r) = o.get_mut("rec").and_then(Value::as_object_mut) {
            r.remove("raw");
            r.remove("out");
        }
        if o.get("thumb").and_then(Value::as_str).is_some_and(|t| !t.starts_with("http://") && !t.starts_with("https://")) {
            o.remove("thumb");
        }
    }
}

/// 素材给手机看的样子：没有电脑上的路径，封面只说有没有（`hasThumb`，按素材编号另外取）
pub fn asset_json(a: &Asset) -> Value {
    let mut v = serde_json::to_value(a).unwrap_or_default();
    strip_asset(&mut v);
    v
}

/// 同 [`asset_json`]，对已经变成 JSON 的素材做
pub fn strip_asset(v: &mut Value) {
    if let Some(o) = v.as_object_mut() {
        o.remove("path");
        let has = o.remove("thumb").and_then(|t| t.as_str().map(|p| std::path::Path::new(p).exists())).unwrap_or(false);
        o.insert("hasThumb".into(), json!(has));
    }
}

/// 搜台词给手机看的样子：和界面拿到的一样（`{total, assets, groups: [{asset, lines, more}]}`），每组里的素材换成 [`asset_json`]
pub fn cues_search(core: &Core, q: &str, per: Option<usize>, kind: Option<String>) -> Result<Value> {
    let mut v = serde_json::to_value(super::library::cues_search(core, q, per, kind)?)?;
    strip_cue_groups(&mut v);
    Ok(v)
}

/// 搜台词的结果里每组的素材换成给手机看的样子
pub fn strip_cue_groups(v: &mut Value) {
    if let Some(groups) = v.get_mut("groups").and_then(Value::as_array_mut) {
        for g in groups {
            if let Some(a) = g.get_mut("asset") {
                strip_asset(a);
            }
        }
    }
}
