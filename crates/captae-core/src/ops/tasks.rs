//! 后台任务：转换、字幕、剪辑、剪出句子、拼接、预设试运行。
//! 都是「起一个后台任务（`Core::run_task`，进度走 task 事件）→ 做完把结果放进素材库、挂在原素材下面」这个样子。

use super::asset_path;
use crate::ffmpeg::{ConvertOpts, Quality, TrimOpts};
use crate::presets::{self, Preset, StepResult};
use crate::subtitle::{Embed, LineCut, SubOpts, SubStyle};
use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

/// 任务做完得到一个文件：放进素材库、挂在 `parent` 下面，回 `{path, assetId}`
async fn file_done(core: &Core, out: Value, parent: i64) -> Result<Value> {
    let out: PathBuf = serde_json::from_value(out)?;
    let nid = core.import_file(&out, Some(parent), None).await?;
    Ok(json!({"path": out, "assetId": nid}))
}

/// `probe_link`：下载页的「选清晰度和格式」：读这个链接有哪几路、各多大（`probe::ProbeInfo`）。登录状态的规矩和下载时一样：
/// 已登录的网站直接带上，YouTube 报要登录 / 要验证才带
pub async fn probe_link(core: &Core, url: &str) -> Result<crate::probe::ProbeInfo> {
    use crate::errors::{failure_in, from_anyhow, ErrorCode};
    // 有几条链接时不猜是哪一条，和 Core::add 一样
    let links = crate::detect::pick_links(url);
    if links.len() > 1 {
        return Err(anyhow!(tr!("这段文字里有{n}个链接，一次给一个", n = links.len())));
    }
    let url = crate::detect::canonical(&links.into_iter().next().unwrap_or_default());
    // 视频号要先看过说明才解析（Core::add 也是这样），它也没有几档可选
    if crate::channels::is_share(&url) {
        return Err(anyhow!(tr!("这个链接没有别的清晰度可选，直接下载就行")));
    }
    let (tools, http, none) = (core.toolbox(), core.http(), Default::default());
    let req = crate::model::AddRequest::default();
    let read = |auth: crate::login::Auth| {
        let (tools, http, url, none) = (&tools, &http, &url, &none);
        async move { crate::probe::probe_with(tools, http, url, none, &auth).await }
    };
    let auth = core.auth_for_url(&url, &req, true, false).await;
    let (had, mut browser) = (!auth.is_empty(), auth.browser.clone());
    let mut r = read(auth).await;
    if !had && r.as_ref().err().and_then(failure_in).is_some_and(|f| matches!(f.code, ErrorCode::NeedLogin | ErrorCode::NeedVerify)) {
        let a = core.auth_for_url(&url, &req, true, true).await;
        if !a.is_empty() {
            browser = a.browser.clone();
            r = read(a).await;
        }
    }
    // 浏览器里的登录状态读不出来时整个读取都会失败：不带它再读一次（下载时也是这样，queue.rs）
    let unreadable = |b: &String| r.as_ref().err().and_then(failure_in).is_some_and(|f| crate::login::browser_failure_hint(&format!("{}\n{}", f.raw, f.message), b).is_some());
    if browser.as_ref().is_some_and(unreadable) {
        r = read(Default::default()).await;
    }
    r.map_err(|e| anyhow!(from_anyhow(&e, &url).message))
}

/// `task_convert`：转格式（`format` 如 MP4 / MP3，`height` 只缩小不放大，`quality` 是 high / small 这几档）
pub async fn convert(core: &Core, id: i64, format: String, height: Option<u32>, quality: Option<String>) -> Result<Value> {
    let (a, p) = asset_path(core, id)?;
    let opts = ConvertOpts { height, quality: Quality::parse(quality.as_deref()) };
    let tools = core.toolbox();
    let f2 = format.clone();
    let out = core
        .run_task("convert", format!("{} → {format}", a.title), Some(id), |rep| async move {
            let o = crate::ffmpeg::convert_with(&tools, &p, &f2, None, &opts, vec![], |x| rep.pct(x)).await?;
            Ok(json!(o))
        })
        .await?;
    file_done(core, out, id).await
}

/// `task_subtitle`：取网站字幕或本地识别，可选翻译；`embed` 给了时再把字幕放进视频（字幕轨 / 烧进画面，`style` 是样式）、得到一个新素材
pub async fn subtitle(core: &Core, id: i64, opts: SubOpts, embed: Option<Embed>, style: SubStyle) -> Result<Value> {
    let (a, p) = asset_path(core, id)?;
    let url = if a.page.is_empty() { a.url.clone() } else { a.page.clone() };
    let c2 = core.clone();
    let p2 = p.clone();
    // 任务标题先单独算好：tr! 的参数是借用（&dyn Display，不能跨线程），不能一直留到下面的 .await
    let title = tr!("{title} 的字幕", title = a.title);
    // 进度：放字幕轨只是照搬，几秒钟；烧进画面要重新编码，占四成
    let k = match embed {
        // 要翻译时一共五步，取字幕、翻译、导出是前四步（subtitle::run 按四步报），放进视频是最后一步：正好对上界面的步骤
        Some(_) if opts.translate_to.is_some() => 0.8,
        Some(Embed::Burn) => 0.6,
        Some(Embed::Track) => 0.9,
        None => 1.0,
    };
    core.run_task("subtitle", title, Some(id), |rep| async move {
        let r = crate::subtitle::run(&c2, id, &url, &p2, &opts, |x| rep.pct(x * k)).await?;
        let mut v = serde_json::to_value(&r)?;
        v["preview"] = json!(r.list.iter().take(6).map(|c| (crate::util::clock(c.start).max("0:00".into()), c.text.clone())).collect::<Vec<_>>());
        if let Some(how) = embed {
            // 导出的格式可能是 TXT（没有时间轴），放进视频用字幕内容另写一份（subtitle::embed_tracks、burn_result）
            let on = |x: f64| rep.pct(k + x * (1.0 - k));
            let b = match how {
                Embed::Track => crate::subtitle::embed_tracks(&c2, &p2, &r, style, on).await?,
                Embed::Burn => crate::subtitle::burn_result(&c2, &p2, &r, style, on).await?,
            };
            // 字段名沿用烧进画面那时候的（界面、网页版、AI 助手都认它）
            v["burnedId"] = json!(c2.import_file(&b, Some(id), None).await?);
            v["burned"] = json!(b);
            v["embed"] = json!(how);
        }
        Ok(v)
    })
    .await
}

/// `task_trim`：剪出一段
pub async fn trim(core: &Core, id: i64, opts: TrimOpts) -> Result<Value> {
    let (a, p) = asset_path(core, id)?;
    let tools = core.toolbox();
    // 任务标题先单独算好（同 subtitle）
    let title = tr!("{title} 片段", title = a.title);
    let c2 = core.clone();
    let out = core
        .run_task("trim", title, Some(id), |rep| async move {
            // 对象存储：要换上的那段声音也是素材库里的文件，一样要先取回临时盘（被剪的那条 run_task 已经取了）。
            // 原来漏了这一个：声音文件转存以后本地没有，换声音必然报「找不到要换上的声音文件」
            let _audio = match &opts.replace_audio {
                Some(a) => Some(c2.hold(std::path::Path::new(a)).await?),
                None => None,
            };
            let o = crate::ffmpeg::trim(&tools, &p, &opts, None, vec![], |x| rep.pct(x)).await?;
            Ok(json!(o))
        })
        .await?;
    file_done(core, out, id).await
}

/// `task_cut_lines`：剪出这一句 / 几句拼成一段（`subtitle::cut_lines`）：进度挂在第一句的素材上，结果放进素材库、挂在它下面
pub async fn cut_lines(core: &Core, lines: Vec<LineCut>) -> Result<Value> {
    let Some(first) = lines.first().map(|l| l.id) else {
        bail!(tr!("没有选句子"));
    };
    let title = if lines.len() > 1 { tr!("拼成一段（{n} 句）", n = lines.len()) } else { tr!("剪出这一句") };
    let c2 = core.clone();
    let out = core
        .run_task("trim", title, Some(first), |rep| async move {
            // 对象存储：每一句所在的素材都要先取回临时盘（第一句的 run_task 已经取了）
            let mut held = vec![];
            for l in lines.iter().skip(1) {
                held.push(c2.hold_asset(l.id).await?);
            }
            let o = crate::subtitle::cut_lines(&c2, &lines, |x| rep.pct(x)).await?;
            Ok(json!(o))
        })
        .await?;
    file_done(core, out, first).await
}

/// `task_concat`：拼接：按 ids 的顺序，结果放在第一段旁边并加入素材库。
pub async fn concat(core: &Core, ids: Vec<i64>) -> Result<Value> {
    if ids.len() < 2 {
        bail!(tr!("至少选两段视频"));
    }
    let mut paths = vec![];
    for id in &ids {
        let (a, p) = asset_path(core, *id)?;
        if a.kind != "video" {
            bail!(tr!("「{title}」不是视频，只能拼接视频", title = a.title));
        }
        paths.push(p);
    }
    let first = ids[0];
    let tools = core.toolbox();
    let n = paths.len();
    // 任务标题先单独算好（同 subtitle）
    let title = tr!("拼接 {n} 段视频", n = n);
    let c2 = core.clone();
    let out = core
        .run_task("concat", title, Some(first), |rep| async move {
            // 对象存储：每一段都要先取回临时盘（第一段的 run_task 已经取了）
            let mut held = vec![];
            for p in paths.iter().skip(1) {
                held.push(c2.hold(p).await?);
            }
            let o = crate::ffmpeg::concat(&tools, &paths, None, |x| rep.pct(x)).await?;
            Ok(json!(o))
        })
        .await?;
    file_done(core, out, first).await
}

/// `preset_trial`：预设试运行：拿素材库里的一个素材（没指定就用最近下载的）真的跑一遍下载之后的步骤。
/// 立即返回 `{task, assetId, title}`；每一步的开始和结果交给 `on_step`（任务编号、这一步），整体进度走普通的 task 事件。
/// 各入口把 `on_step` 变成给页面的 `preset_step` 事件（[`preset_step_event`]）。要在 tokio 运行时里调（后台另起一个任务）
pub async fn preset_trial(core: &Core, preset: Preset, asset_id: Option<i64>, on_step: impl Fn(u64, &StepResult) + Send + Sync + 'static) -> Result<Value> {
    let asset = match asset_id {
        Some(id) => super::asset(core, id)?,
        None => {
            let q = crate::library::Query { limit: Some(50), ..Default::default() };
            let (items, _) = core.lib.query(&q)?;
            items.into_iter().find(|a| a.exists && a.kind != "image").ok_or_else(|| anyhow!(tr!("素材库里还没有能用来试运行的视频或音频")))?
        }
    };
    if !asset.exists {
        bail!(tr!("文件已经不在了：{path}", path = asset.path.display()));
    }
    let aid = asset.id;
    let id = core.new_task_id();
    let title = tr!("试运行「{name}」· {title}", name = preset.name, title = asset.title);
    let core = core.clone();
    tokio::spawn(async move {
        let c2 = core.clone();
        let _ = core
            .run_task_as(id, "preset", title, Some(aid), |rep| async move {
                let n = preset.steps.len().max(1) as f64;
                let r = presets::run_steps(&c2, &preset, aid, true, |s| {
                    on_step(id, s);
                    if s.status != "run" {
                        rep.pct((s.index + 1) as f64 / n);
                    }
                })
                .await;
                match r.failed {
                    Some(f) => Err(anyhow!(f)),
                    None => Ok(serde_json::to_value(r)?),
                }
            })
            .await;
    });
    Ok(json!({"task": id, "assetId": aid, "title": asset.title}))
}

/// 预设试运行的一步给页面的事件：`{"type": "preset_step", "task": <任务编号>, "step": {…}}`
pub fn preset_step_event(task: u64, step: &StepResult) -> Value {
    json!({"type": "preset_step", "task": task, "step": step})
}
