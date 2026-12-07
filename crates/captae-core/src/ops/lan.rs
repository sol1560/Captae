//! 局域网里的手机（`captae-remote`，以及 `captae-api` 的 `Lan` 入口）能带什么、看到什么。
//!
//! 手机配对以后拿到的是一张长期有效的令牌，所以它能做的事比电脑上的界面少：加任务只认链接和几个选项，
//! 看到的任务和素材里没有电脑上的文件路径（文件、封面按素材编号另外取）。两处入口用同一套规则，写在这里。

use crate::library::Asset;
use crate::model::{AddRequest, Job, Section};
use crate::tasks::TaskStatus;
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// 这台电脑会的、手机用得上的事（`GET /v1/info` 的 `caps`，1.0 第 4 阶段加的）。
/// 手机按名字决定带不带新参数、调不调新地址、界面上出不出对应的入口；0.5.0 的电脑端不报这一项，就是一样都不会。
/// - `categories`：`GET /v1/categories`，`/v1/library` 认 `category`
/// - `cues`、`cues_search`：某条素材的逐句字幕、搜台词
/// - `section`：加任务时认 `section`（只下一段）
/// - `edl`：读写剪辑方案；`timeline`：关键帧、时间轴的小图、带范围的波形；`export`：按方案导出、看进度、取消
/// - `playable`：系统播放器能不能放、换封装的那一份
///
/// 画面搜索（`frames_search`）不在这张固定的表里：它要看这台电脑现在搜不搜得了，见 [`caps`]
pub const CAPS: &[&str] = &["categories", "cues", "cues_search", "section", "edl", "timeline", "export", "playable"];

/// `GET /v1/info` 回的能力清单：固定的那几项，加上 `frames_search`（`GET /v1/frames/search`）。
/// 画面搜索只在现在真的搜得了时才报：这个程序算得了向量、开关开着、模型下好了、模型自检没说用不了。
/// 模型没下时不报：手机上的「画面」那一组就不出现，不摆一个永远是空的入口。手机每次连上都重新读这张清单
pub fn caps(core: &Core) -> Vec<&'static str> {
    let mut v = CAPS.to_vec();
    let st = super::vision::status(core);
    if st.available && st.enabled && st.model.have && st.model.unusable.is_none() {
        v.push("frames_search");
    }
    v
}

/// 手机按画面内容搜：`{status, total, groups: [{asset, hits: [{at, score}], more}]}`。
/// `asset` 和素材库里的一样（没有电脑上的路径），每一帧只有第几秒和分数；小图手机按「素材 + 第几秒」走时间轴的那条取（`/v1/library/{id}/frame`）。
/// `status` 是一个词：`ok`、`off`（开关关着）、`no_model`、`unusable`（模型自检说这台电脑上用不了）、`indexing`（素材还没看完，结果可能不全）
pub async fn frames_search(core: &Core, q: &str, kind: Option<String>) -> Result<Value> {
    let found = super::vision::frames_search(core, q, kind, None).await?;
    let st = &found.status;
    let word = if !st.available || st.model.unusable.is_some() {
        "unusable"
    } else if !st.enabled {
        "off"
    } else if !st.model.have {
        "no_model"
    } else if st.indexed < st.total {
        "indexing"
    } else {
        "ok"
    };
    let mut v = serde_json::to_value(&found)?;
    super::vision::strip_for_lan(&mut v);
    v["status"] = json!(word);
    Ok(v)
}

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

/// 同 [`add_request`]，另外认「只下一段」（`section`：起止秒数；1.0 第 4 阶段加的）。时间段不对（结束早于开始、从头到尾）在这里就拒掉
pub fn add_request_with(url: &str, quality: Option<String>, format: Option<String>, audio_only: bool, preset: Option<String>, section: Option<Section>, phone: &str) -> Result<AddRequest> {
    let mut r = add_request(url, quality, format, audio_only, preset, phone)?;
    if let Some(s) = &section {
        s.check().map_err(|m| anyhow!(m))?;
    }
    r.section = section;
    Ok(r)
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

/// 一句要回给手机的说明里有没有电脑上的路径（文件不在了、ffmpeg 报的错里常带着完整路径）：有就换成一句不带路径的。
/// 认的是保存位置、数据目录这几处和用户的主目录
pub fn scrub(core: &Core, msg: &str) -> String {
    let p = &core.paths;
    let mut roots: Vec<String> = [&p.data, &p.work, &p.movies, &p.music, &p.pictures, &p.documents, &p.thumbs, &p.shares].iter().map(|x| x.display().to_string()).collect();
    roots.push(core.settings().save_dir.clone());
    for k in ["HOME", "USERPROFILE"] {
        roots.extend(std::env::var(k).ok());
    }
    // 目录各退一层也算（「影片 › Captae」的上一层就是用户的影片文件夹）
    let parents: Vec<String> = [&p.data, &p.movies, &p.music, &p.pictures, &p.documents].iter().filter_map(|x| x.parent()).map(|x| x.display().to_string()).collect();
    roots.extend(parents);
    if roots.iter().any(|r| r.len() > 3 && msg.contains(r.as_str())) {
        return tr!("电脑上没有做成，原因在电脑上的 Captae 里看");
    }
    msg.to_string()
}

/// 「按剪辑方案导出」的任务给手机看的样子：进度、第几段、做完以后几个文件多长；没有电脑上的路径（`assets` 是导出好以后新素材的编号）。
/// 别的后台任务（转换、字幕……）不给手机，回 None
pub fn export_json(core: &Core, t: &TaskStatus, assets: Option<&[i64]>) -> Option<Value> {
    if t.kind != "export" {
        return None;
    }
    let r = t.result.as_ref();
    let err = match t.st {
        "cancel" => Some(crate::tasks::CANCELLED.to_string()),
        "err" => Some(scrub(core, t.err.as_deref().unwrap_or_default())),
        _ => None,
    };
    Some(json!({
        "id": t.id,
        "assetId": t.asset_id,
        "title": t.title,
        "pct": t.pct,
        "st": t.st,
        "note": t.note,
        "eta": t.eta,
        "step": t.step,
        "err": err,
        "files": r.and_then(|r| r["files"].as_array().map(Vec::len)),
        "secs": r.and_then(|r| r["secs"].as_f64()),
        "ranges": r.map(|r| r["ranges"].clone()),
        "assetIds": assets,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scrub_and_export_shape() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(crate::Options { paths: crate::Paths::portable(dir.path()), sidecar_dir: None, restore: false }).await.unwrap();
        let inside = core.paths.movies.join("片子.mp4").display().to_string();
        assert!(!scrub(&core, &format!("文件已经不在了：{inside}")).contains(&inside));
        assert_eq!(scrub(&core, "还没有标出要留的片段"), "还没有标出要留的片段");
        let mut t = TaskStatus { id: 7, kind: "export".into(), title: "导出「片子」的 2 段".into(), asset_id: Some(3), pct: 40.0, st: "run", result: None, err: None, note: Some("正在导出第 1 段，共 2 段".into()), eta: None, src: None, step: Some((1, 2)), wait: None, pack: None };
        let v = export_json(&core, &t, None).unwrap();
        assert_eq!((v["id"].as_u64(), v["assetId"].as_i64(), v["st"].as_str(), v["step"].clone()), (Some(7), Some(3), Some("run"), json!([1, 2])));
        // 做完：只说几个文件、多长，不带路径
        t.st = "ok";
        t.result = Some(json!({"files": [inside.clone()], "ranges": [[0.0, 3.0]], "secs": 3.0}));
        let v = export_json(&core, &t, Some(&[9]));
        let text = v.as_ref().unwrap().to_string();
        assert!(!text.contains(&inside) && !text.contains("Movies"), "{text}");
        assert_eq!((v.as_ref().unwrap()["files"].as_u64(), v.as_ref().unwrap()["assetIds"].clone()), (Some(1), json!([9])));
        // 出错：原因里带着路径的换掉
        t.st = "err";
        t.err = Some(format!("{inside}: No such file or directory"));
        assert!(!export_json(&core, &t, None).unwrap().to_string().contains(&inside));
        // 别的任务不给
        t.kind = "convert".into();
        assert!(export_json(&core, &t, None).is_none());
        // 只下一段：时间段不对的拒掉
        let sec = |start, end| Some(Section { start, end, precise: false });
        assert!(add_request_with("https://example.com/a", None, None, false, None, sec(90.0, Some(30.0)), "iPhone").is_err());
        assert!(add_request_with("https://example.com/a", None, None, false, None, sec(0.0, None), "iPhone").is_err());
        let r = add_request_with("https://example.com/a", None, None, false, None, sec(90.0, Some(185.0)), "iPhone").unwrap();
        assert_eq!((r.section.map(|s| (s.start, s.end)), r.origin.as_deref()), (Some((90.0, Some(185.0))), Some("remote:iPhone")));
    }
}
