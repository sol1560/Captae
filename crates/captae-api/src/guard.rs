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
            // 外部工具（yt-dlp、ffmpeg、aria2、Python、JS 运行时）用哪个程序也不能从网页上改：服务器上它们是镜像里带的，页面上没有这几栏；
            // 收下的话，拿到会话的人就能让服务器把容器里任意一个可执行文件当成 ffmpeg 来启动
            const TOOL_PATHS: [&str; 5] = ["ytdlpPath", "ffmpegPath", "aria2Path", "pythonPath", "jsRuntimePath"];
            if args.get("patch").and_then(Value::as_object).is_some_and(|p| TOOL_PATHS.iter().any(|k| p.contains_key(*k))) {
                tracing::debug!("网页版改设置带了外部工具的路径");
                return Err(bad());
            }
            // 页面拿到的代理地址里密码是抹掉的（见 `shape`）：原样发回来（只改了别的部分）时把存着的密码放回去
            if let Some(u) = args.get("patch").and_then(|p| p.get("proxyUrl")).and_then(Value::as_str) {
                let kept = keep_proxy_password(u, &api.core().settings().proxy_url);
                args["patch"]["proxyUrl"] = Value::String(kept);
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
        // 网页版剪辑换上的声音也是一条路径：只认素材库里的，或者保存位置下面已有的文件（2026-12-08 安全扫描 F12）。
        // 素材库里的单独认：转存到对象存储的，本地已经没有这个文件了
        (Entry::Web, "task_trim") => {
            if let Some(v) = args.get("opts").and_then(|o| o.get("replace_audio")).filter(|v| !v.is_null()) {
                let p = Path::new(v.as_str().ok_or_else(bad)?);
                if files::resolve(api.core(), p).is_none() && !matches!(api.core().lib.by_path(p), Ok(Some(_))) {
                    tracing::debug!("网页版剪辑要换上的声音不在素材库和保存位置里");
                    return Err(bad());
                }
            }
        }
        _ => {}
    }
    Ok(args)
}

/// 代理地址里密码那一段的位置（`协议://用户名:密码@地址`）：以最后一个 `@` 为界，和 `url` 库、curl、yt-dlp 的拆法一样
fn password_at(u: &str) -> Option<std::ops::Range<usize>> {
    let start = u.find("://")? + 3;
    let end = start + u[start..].find(['/', '?', '#']).unwrap_or(u.len() - start);
    let at = start + u[start..end].rfind('@')?;
    let colon = start + u[start..at].find(':')?;
    Some(colon + 1..at)
}

/// 页面发回来的代理地址里密码还是抹掉的样子（`***`），用户名没变、**还是原来那台机器**（端口可以改）：换回存着的那个密码。
/// 别的情况原样用页面给的。
/// 换了机器就不换回：不然只要知道用户名（页面上本来就看得到），把地址改成别的机器、密码照写 `***`，
/// 服务器就会带着真密码去连那台机器（「测试代理」当场就连），密码打码就白打了。
///
/// 是不是同一台机器，用真去连的时候那个 `url` 库来拆（2026-12-08 安全扫描 F9）：原来自己找第一个 `@`，
/// `http://用户:***@原来的代理:@别的机器` 看着还是原来那台，真连的却是最后那个 `@` 后面的。
/// 各家拆法可能不一样的写法（不止一个 `@`、反斜杠、空白和控制字符）一律不换回
pub fn keep_proxy_password(new: &str, stored: &str) -> String {
    let swap = || -> Option<String> {
        if new.matches('@').count() != 1 || new.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (np, sp) = (password_at(new)?, password_at(stored)?);
        if &new[np.clone()] != "***" {
            return None;
        }
        let same = |a: &url::Url, b: &url::Url| a.username() == b.username() && a.host_str().is_some_and(|h| b.host_str().is_some_and(|x| h.eq_ignore_ascii_case(x)));
        let (nu, su) = (url::Url::parse(new).ok()?, url::Url::parse(stored).ok()?);
        let full = format!("{}{}{}", &new[..np.start], &stored[sp], &new[np.end..]);
        // 换回以后再拆一遍：连的还是页面写的那台（端口也没变）才算数
        let fu = url::Url::parse(&full).ok()?;
        (same(&nu, &su) && same(&fu, &nu) && fu.port_or_known_default() == nu.port_or_known_default()).then_some(full)
    };
    swap().unwrap_or_else(|| new.to_string())
}

/// 网页版：设置里代理地址的密码不原样给页面（`socks5://user:***@host:1080`）。设置本身里密码是原样的，要用它登录代理；
/// 页面只要知道填没填、填的是哪台
fn mask_settings(settings: &mut Value) {
    if let Some(u) = settings.get("proxyUrl").and_then(Value::as_str) {
        let red = captae_core::net::redact(u);
        settings["proxyUrl"] = Value::String(red);
    }
}

/// 推给页面的事件：网页版的「设置变了」同样抹掉代理密码。回 None 表示这条事件照原样发
pub(crate) fn shape_event(api: &Api, ev: &captae_core::Event) -> Option<String> {
    if api.entry() != Entry::Web || !matches!(ev, captae_core::Event::Settings { .. }) {
        return None;
    }
    let mut v = serde_json::to_value(ev).ok()?;
    mask_settings(v.get_mut("settings")?);
    Some(v.to_string())
}

/// 命令做完以后看回去的东西：手机拿到的任务和素材里没有电脑上的路径；网页版拿到的设置里没有代理密码
pub(crate) fn shape(api: &Api, cmd: &str, mut out: Value) -> Value {
    if api.entry() == Entry::Web {
        match cmd {
            "boot" => {
                if let Some(s) = out.get_mut("settings") {
                    mask_settings(s);
                }
            }
            "set_settings" => mask_settings(&mut out),
            _ => {}
        }
        return out;
    }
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
