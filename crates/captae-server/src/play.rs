//! 这条素材浏览器放不放得了：服务器用 ffprobe 看编码，不看扩展名（验证 S3 第 7 节：Chrome 里 MKV 这个封装本身能放，
//! 问题在编码；HEVC 有声音没画面、AC3 有画面没声音，而且都不报错，所以不能等浏览器出错再说）。
//!
//! 结果放进素材的 `play` 字段：`{ok: true}`，或者 `{ok: false, why: "video" | "audio", vcodec, acodec}`（界面怎么画不归这里）。
//! 能放的：画面 H.264 / VP9 / AV1（VP8 也算），声音 AAC / Opus / MP3（Vorbis、FLAC、PCM 也算）。服务器不知道是哪家浏览器，
//! 这张表按 Chrome、Edge、Firefox 和新一些的 Safari 都放得了的来。
//! 看过的结果按素材存在 `asset_cache` 里（键 `play`，带着文件的大小和修改时间，文件换了重新看）。
//! 取一条素材时当场看；取一页列表时只带已经看过的，没看过的放到后台去看（下次就有了）。

use captae_core::Core;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

const KEY: &str = "play";

/// ffprobe 说的编码名 → 界面上写的名字
pub fn codec_label(c: &str) -> String {
    match c {
        "h264" => "H.264".into(),
        "hevc" | "h265" => "HEVC".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "vp8" => "VP8".into(),
        "mpeg4" => "MPEG-4".into(),
        "mpeg2video" => "MPEG-2".into(),
        "prores" => "ProRes".into(),
        "aac" => "AAC".into(),
        "mp3" => "MP3".into(),
        "opus" => "Opus".into(),
        "vorbis" => "Vorbis".into(),
        "flac" => "FLAC".into(),
        "ac3" => "AC3".into(),
        "eac3" => "E-AC3".into(),
        "dts" => "DTS".into(),
        "truehd" => "TrueHD".into(),
        "alac" => "ALAC".into(),
        c if c.starts_with("pcm_") => "PCM".into(),
        c => c.to_ascii_uppercase(),
    }
}

/// 按编码下结论。`kind` 是素材的类型：声音文件里的「画面」是封面图，不算
pub fn verdict(kind: &str, vcodec: Option<&str>, acodec: Option<&str>) -> Value {
    let v_ok = kind != "video" || vcodec.is_none_or(|c| matches!(c, "h264" | "vp9" | "av1" | "vp8"));
    let a_ok = acodec.is_none_or(|c| matches!(c, "aac" | "mp3" | "opus" | "vorbis" | "flac") || c.starts_with("pcm_"));
    if v_ok && a_ok {
        return json!({"ok": true});
    }
    json!({
        "ok": false,
        "why": if v_ok { "audio" } else { "video" },
        "vcodec": vcodec.filter(|_| kind == "video").map(codec_label).unwrap_or_default(),
        "acodec": acodec.map(codec_label).unwrap_or_default(),
    })
}

/// 文件的记号：大小和修改时间。文件已经传到对象存储、本地没有时，用传之前记下的那两样（同一个文件算出来是同一个记号）
fn sig(core: &Core, p: &Path) -> Option<String> {
    match std::fs::metadata(p) {
        Ok(m) => {
            let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
            Some(format!("{}-{t}", m.len()))
        }
        Err(_) => core.stored(p).map(|s| format!("{}-{}", s.size, s.mtime)),
    }
}

/// 对象存储：本地那一份删掉之前看一眼编码、记下来（之后取素材时直接用，不用再去读对象存储）
pub async fn look_before_evict(core: &Core, id: i64, path: &Path) {
    let Ok(Some(a)) = core.lib.get(id) else { return };
    if !matches!(a.kind.as_str(), "video" | "audio") {
        return;
    }
    let Some(sig) = sig(core, path) else { return };
    if cached(core, id, &sig).is_none() {
        look(core, id, &a.kind, path, &sig).await;
    }
}

fn cached(core: &Core, id: i64, sig: &str) -> Option<Value> {
    let (v, _) = core.lib.cache_get(id, KEY).ok()??;
    let v: Value = serde_json::from_str(&v).ok()?;
    (v["sig"] == sig).then(|| v["play"].clone())
}

async fn look(core: &Core, id: i64, kind: &str, path: &Path, sig: &str) -> Option<Value> {
    // 文件在对象存储里、本地没有：让 ffprobe 直接读那边（它只读文件头那几段），不把整个文件取回来。
    // 这个地址是服务器自己配的对象存储，不是别人给的链接：不过内网地址那一道检查
    let remote = if path.is_file() { None } else { core.tool_url(path) };
    let (tools, src) = match &remote {
        Some(u) => (core.toolbox_for(false), Path::new(u.as_str())),
        None => (core.toolbox(), path),
    };
    let p = tokio::time::timeout(Duration::from_secs(if remote.is_some() { 30 } else { 15 }), captae_core::ffmpeg::probe(&tools, src)).await.ok()?.ok()?;
    let v = verdict(kind, p.vcodec.as_deref(), p.acodec.as_deref());
    let _ = core.lib.cache_set(id, KEY, &json!({"sig": sig, "play": v}).to_string());
    Some(v)
}

/// 给一条素材（`library_get` / `library_query` 回的 JSON）带上 `play`。只管视频和声音。
/// `wait`：没看过的当场看（取一条时）；否则放到后台，这次先不带
pub async fn attach(core: &Core, asset: &mut Value, wait: bool) {
    let (Some(id), Some(kind), Some(path)) = (asset.get("id").and_then(Value::as_i64), asset.get("type").and_then(Value::as_str).map(str::to_string), asset.get("path").and_then(Value::as_str).map(std::path::PathBuf::from)) else { return };
    if !matches!(kind.as_str(), "video" | "audio") {
        return;
    }
    let Some(sig) = sig(core, &path) else { return };
    if let Some(v) = cached(core, id, &sig) {
        asset["play"] = v;
        return;
    }
    if wait {
        if let Some(v) = look(core, id, &kind, &path, &sig).await {
            asset["play"] = v;
        }
        return;
    }
    // 后台看：同时最多两个 ffprobe
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let core = core.clone();
    tokio::spawn(async move {
        let Ok(_slot) = SLOTS.acquire().await else { return };
        if cached(&core, id, &sig).is_none() {
            look(&core, id, &kind, &path, &sig).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdict_by_codec() {
        for (v, a) in [("h264", "aac"), ("vp9", "opus"), ("av1", "opus"), ("h264", "mp3"), ("vp8", "vorbis")] {
            assert_eq!(verdict("video", Some(v), Some(a)), json!({"ok": true}), "{v} + {a}");
        }
        assert_eq!(verdict("video", Some("hevc"), Some("aac")), json!({"ok": false, "why": "video", "vcodec": "HEVC", "acodec": "AAC"}));
        assert_eq!(verdict("video", Some("h264"), Some("ac3")), json!({"ok": false, "why": "audio", "vcodec": "H.264", "acodec": "AC3"}));
        // 两样都放不了：先说画面
        assert_eq!(verdict("video", Some("hevc"), Some("eac3"))["why"], "video");
        // 没有声音的视频、只有声音的文件
        assert_eq!(verdict("video", Some("h264"), None), json!({"ok": true}));
        assert_eq!(verdict("audio", None, Some("flac")), json!({"ok": true}));
        // 声音文件里的封面图（mjpeg）不算画面
        assert_eq!(verdict("audio", Some("mjpeg"), Some("mp3")), json!({"ok": true}));
        assert_eq!(verdict("audio", Some("mjpeg"), Some("alac")), json!({"ok": false, "why": "audio", "vcodec": "", "acodec": "ALAC"}));
        assert_eq!(codec_label("pcm_s16le"), "PCM");
    }
}
