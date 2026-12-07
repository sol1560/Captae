//! 启动快照、设置里的各种状态、下载引擎、语音转文字的安装。

use crate::presets::{Preset, Step};
use crate::{tr, Core};
use anyhow::Result;
use serde_json::{json, Value};

/// `boot`：界面启动时要的整份快照。`mcp_command` 是 AI 助手页显示的那条命令（桌面端给出安装包里 `captae` 的位置，别的入口给一个固定的字）
pub fn boot(core: &Core, mcp_command: &str) -> Result<Value> {
    let c = core;
    let tools: Vec<Value> = crate::agent::TOOLS.iter().map(|t| json!({"name": crate::agent::display_name(t.name), "label": t.label})).collect();
    let sniffed: Vec<Value> = c.sniffed().into_iter().map(|s| serde_json::to_value(s).unwrap()).collect();
    Ok(json!({
        // 界面语言：settings.language 为空（跟随系统）时用 systemLang；lang 是现在实际用的（i18n.rs）
        "systemLang": crate::i18n::system().code(),
        "lang": crate::i18n::current().code(),
        "settings": c.settings(),
        "jobs": c.jobs(),
        // 还在跑的后台任务（转换、字幕、导出、传到对象存储……）：页面重连以后拿它换掉自己记着的（见 Core::tasks_now）
        "tasks": c.tasks_now(),
        "sniffed": sniffed,
        "presets": c.presets(),
        "libraryCount": c.lib.count()?,
        // 素材库的分类（侧栏「分类」那一组）
        "categories": c.lib.categories()?.0,
        "tools": tools,
        "calls": c.lib.calls(100)?,
        "mcpCommand": mcp_command,
    }))
}

/// `save_dir_label`：保存位置给人看的说法。没改过时是系统里那个文件夹的叫法：macOS「影片」，Windows、Linux（GNOME、KDE 的中文界面）「视频」
pub fn save_dir_label(core: &Core) -> String {
    let s = core.settings();
    if s.save_dir.is_empty() {
        if cfg!(target_os = "macos") {
            tr!("影片 › Captae")
        } else {
            tr!("视频 › Captae")
        }
    } else {
        s.save_dir
    }
}

/// `deps_status`：外部工具的状态。语音转文字那一项顺带告诉界面哪些模型已经下载好了
pub async fn deps_status(core: &Core) -> Value {
    let tools = core.toolbox();
    let mut v = json!(tools.status().await);
    if let Some(w) = v.as_array_mut().and_then(|a| a.iter_mut().find(|d| d["key"] == "whisper")) {
        w["models"] = json!(core.whisper_models());
    }
    // M3：加入 Apple Music 的「更准的对时间」（只在 Mac 版有）：bytes 没装时是要下载多大，装了是占多大
    if cfg!(target_os = "macos") {
        let p = crate::music::align::pack_status(core);
        if let Some(a) = v.as_array_mut() {
            a.push(json!({"key": "musicAlign", "ok": p.ok, "bytes": p.bytes, "path": crate::music::align::venv(core)}));
        }
    }
    v
}

/// `install_whisper`：一键安装语音识别（faster-whisper + 模型），作为后台任务跑，进度走 task 事件（kind = setup）。
pub async fn install_whisper(core: &Core, model: Option<String>) -> Result<Value> {
    let model = model.filter(|m| !m.is_empty()).unwrap_or_else(|| core.settings().whisper_model);
    let c2 = core.clone();
    // 组件已经能用、只是这个模型还没下载：只下模型
    let ready = core.toolbox().status().await.iter().any(|d| d.key == "whisper" && d.ok);
    core.run_task("setup", tr!("语音转文字"), None, |rep| async move {
        if ready {
            // M3：用户点了下载，顺带给 M3 以前装的语音识别补上 zhconv（加入 Apple Music 对中文歌词时间用，0.2 MB）
            crate::music::align::ensure_zhconv(&c2).await;
            c2.fetch_whisper_model(&model, |p, note, eta| rep.progress(p, note, eta)).await?;
            return Ok(json!({"model": model}));
        }
        let py = c2.install_whisper(&model, |p, note, eta| rep.progress(p, note, eta)).await?;
        Ok(json!({"python": py, "model": model}))
    })
    .await
}

/// `engine_status`：下载引擎（yt-dlp）的状态：版本、来源（custom / managed / bundled / system）、自动更新的记录、JS 运行时。
pub async fn engine_status(core: &Core) -> Value {
    crate::updater::status(&core.toolbox(), &core.paths.data, core.settings().auto_update).await
}

/// `engine_parts`：设置里 Captae Engine 卡要的数据：各组成部分（站点解析、yt-dlp、FFmpeg、aria2、deno）的版本、来源、许可证，yt-dlp 的更新情况。
pub async fn engine_parts(core: &Core) -> crate::updater::EngineParts {
    crate::updater::parts(&core.toolbox(), &core.paths.data, core.settings().auto_update).await
}

/// `engine_update`：「检查更新」：查 GitHub 上 yt-dlp 的最新版，有就下载、验签、自检后换上。`force` 为真时同一版本也重装一遍。
pub async fn engine_update(core: &Core, force: bool) -> crate::updater::Report {
    use crate::updater::{check, How};
    let how = if force { How::Reinstall } else { How::Manual };
    check(&core.toolbox(), &core.http(), &core.paths.data, how).await
}

/// `proxy_status`：现在走的代理：{mode, http, https, noProxy, pac, system, aria2}。
pub fn proxy_status(core: &Core) -> Value {
    crate::net::status(&core.settings())
}

/// `preset_check`：预设的每一步认不认得
pub fn preset_check(preset: &Preset) -> Vec<bool> {
    preset.steps.iter().map(|s| !matches!(Step::parse(s), Step::Unknown(_))).collect()
}

/// `js_log`：页面脚本出错时写进日志，方便排查用户反馈。
pub fn js_log(level: &str, msg: &str) {
    if level == "error" {
        tracing::error!(target: "ui", "{msg}");
    } else {
        tracing::info!(target: "ui", "{msg}");
    }
}
