//! 除了「这个入口能不能调这条命令」（table.rs），有几条命令按入口多管一层：能带哪些参数（[`check`]）、回去的东西长什么样（[`shape`]）。

use crate::{files, Api, Caller, Entry, Fail};
use captae_core::ops::lan;
use captae_core::tr;
use serde_json::Value;
use std::path::Path;

fn bad() -> Fail {
    Fail::BadRequest(tr!("请求的格式不对"))
}

/// 调命令之前看参数。回的是（可能改写过的）参数
pub(crate) fn check(api: &Api, cmd: &str, mut args: Value, caller: Option<&Caller>) -> Result<Value, Fail> {
    match (api.entry(), cmd) {
        // 手机加任务：只认链接、清晰度、格式、只要声音、预设名。带了保存位置、yt-dlp / ffmpeg 参数、请求头、cookies 这类字段的整个拒掉，不悄悄丢掉那几项
        (Entry::Lan, "add_job") => {
            let req = args.get("req").and_then(Value::as_object).ok_or_else(bad)?;
            if req.keys().any(|k| !lan::ADD_FIELDS.contains(&k.as_str())) {
                tracing::debug!("手机加任务带了不许带的字段：{:?}", req.keys().collect::<Vec<_>>());
                return Err(bad());
            }
            let s = |k: &str| req.get(k).and_then(Value::as_str).map(str::to_string);
            let url = s("url").ok_or_else(bad)?;
            let audio_only = req.get("audio_only").and_then(Value::as_bool).unwrap_or(false);
            let phone = caller.map(|c| c.name.as_str()).unwrap_or("phone");
            let r = lan::add_request(&url, s("quality"), s("format"), audio_only, s("preset"), phone).map_err(|e| Fail::BadRequest(e.to_string()))?;
            args["req"] = serde_json::to_value(r)?;
        }
        // 手机查素材库：一页最多 200 条，不给就是 60（和 captae-remote 的 /v1/library 一样）
        (Entry::Lan, "library_query") => {
            let q = args.get_mut("q").and_then(Value::as_object_mut).ok_or_else(bad)?;
            let limit = q.get("limit").and_then(Value::as_u64).unwrap_or(60).clamp(1, 200);
            q.insert("limit".into(), limit.into());
        }
        // 网页版加任务：存到哪由服务器定；原始参数是高级模式下 AI 助手直接传给底层工具的，网页上不认
        (Entry::Web, "add_job") => {
            let req = args.get("req").and_then(Value::as_object).ok_or_else(bad)?;
            if ["output_dir", "raw_args"].iter().any(|k| req.get(*k).is_some_and(|v| !v.is_null())) {
                tracing::debug!("网页版加任务带了保存位置或原始参数");
                return Err(bad());
            }
        }
        // 网页版的保存位置固定在服务器的数据卷里，设置里只读
        (Entry::Web, "set_settings") => {
            if args.get("patch").and_then(|p| p.get("saveDir")).is_some() {
                return Err(Fail::BadRequest(tr!("这里不能改保存位置")));
            }
        }
        // 网页版放文件进素材库是上传（第 3 阶段）：这条命令收的是服务器上的路径，只认保存位置下面已有的文件
        (Entry::Web, "library_import") => {
            let paths = args.get("paths").and_then(Value::as_array).ok_or_else(bad)?;
            let inside = |p: &Value| p.as_str().is_some_and(|p| files::resolve(api.core(), Path::new(p)).is_some());
            if !paths.iter().all(inside) {
                return Err(Fail::BadRequest(tr!("只能放进 Captae 保存位置里的文件")));
            }
        }
        _ => {}
    }
    Ok(args)
}

/// 命令做完以后看回去的东西：手机拿到的任务和素材里没有电脑上的路径
pub(crate) fn shape(api: &Api, cmd: &str, mut out: Value) -> Value {
    if api.entry() != Entry::Lan {
        return out;
    }
    match cmd {
        "add_job" => lan::strip_job(&mut out),
        "choose_entries" => {
            for j in out.as_array_mut().into_iter().flatten() {
                lan::strip_job(j);
            }
        }
        "library_query" => {
            for a in out.get_mut("items").and_then(Value::as_array_mut).into_iter().flatten() {
                lan::strip_asset(a);
            }
        }
        "library_get" if out.is_object() => lan::strip_asset(&mut out),
        "library_cues_search" => lan::strip_cue_groups(&mut out),
        "library_frames_search" => captae_core::ops::vision::strip_for_lan(&mut out),
        _ => {}
    }
    out
}
