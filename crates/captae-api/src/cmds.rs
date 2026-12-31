//! 命令名 → 核心库里的操作（`captae_core::ops`）。参数和返回值照同名的 Tauri 命令（`apps/desktop/src-tauri/src/`）。
//! 能不能调在进来之前已经查过表（table.rs），这里只管取参数、调、把结果变成 JSON。

use crate::{Api, Entry, Fail};
use captae_core::ffmpeg::TrimOpts;
use captae_core::library::Query;
use captae_core::ops;
use captae_core::presets::Preset;
use captae_core::subtitle::{LineCut, SubOpts};
use captae_core::{tr, AddRequest, Core, JobAction};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;

/// 一次调用的参数对象
pub(crate) struct Args(pub Value);

impl Args {
    /// 界面传的键名是驼峰（Tauri 把 `asset_id` 这样的参数名对应到 `assetId`），两种写法都认
    fn raw(&self, k: &str) -> Option<&Value> {
        let v = self.0.get(k).or_else(|| if k.contains('_') { self.0.get(camel(k)) } else { None })?;
        (!v.is_null()).then_some(v)
    }

    /// 可以不给的参数：没给、给的是 null 都是 None；给了但类型不对报错
    fn opt<T: DeserializeOwned>(&self, k: &str) -> Result<Option<T>, Fail> {
        match self.raw(k) {
            None => Ok(None),
            Some(v) => serde_json::from_value(v.clone()).map(Some).map_err(|e| {
                tracing::debug!("参数 {k} 不对：{e}");
                Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = k))
            }),
        }
    }

    /// 必须给的参数
    fn req<T: DeserializeOwned>(&self, k: &str) -> Result<T, Fail> {
        self.opt(k)?.ok_or_else(|| Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = k)))
    }
}

fn camel(k: &str) -> String {
    let mut out = String::with_capacity(k.len());
    let mut up = false;
    for c in k.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn j<T: Serialize>(v: T) -> Result<Value, Fail> {
    Ok(serde_json::to_value(v)?)
}

/// 要逐个看盘的（只看失效的、清掉失效的）放到别的线程上做：几千条、又是网络盘时要一会儿，不占着处理请求的线程
async fn off_thread<T: Send + 'static>(c: &Core, f: impl FnOnce(&Core) -> T + Send + 'static) -> Result<T, Fail> {
    let c = c.clone();
    tokio::task::spawn_blocking(move || f(&c)).await.map_err(|e| Fail::Failed(e.to_string()))
}

/// 没有返回值的命令
const NONE: Result<Value, Fail> = Ok(Value::Null);

pub(crate) async fn run(api: &Api, cmd: &str, a: &Args) -> Result<Value, Fail> {
    let c = api.core();
    match cmd {
        // ---------------- 启动、设置、状态
        "boot" => j(ops::app::boot(c, &api.0.mcp_command)?),
        "js_log" => {
            ops::app::js_log(&a.opt::<String>("level")?.unwrap_or_default(), &a.opt::<String>("msg")?.unwrap_or_default());
            NONE
        }
        "set_settings" => j(c.patch_settings(&a.req::<Value>("patch")?)?),
        // 网页版的保存位置在服务器上：「影片 › Captae」这种系统文件夹的叫法在那里没有意义，给真实的路径
        "save_dir_label" if api.entry() == Entry::Web && c.settings().save_dir.is_empty() => j(c.paths.movies.display().to_string()),
        "save_dir_label" => j(ops::app::save_dir_label(c)),
        "deps_status" => Ok(ops::app::deps_status(c).await),
        "install_whisper" => j(ops::app::install_whisper(c, a.opt("model")?).await?),
        "engine_status" => Ok(ops::app::engine_status(c).await),
        "engine_parts" => j(ops::app::engine_parts(c).await),
        "engine_update" => j(ops::app::engine_update(c, a.opt("force")?.unwrap_or(false)).await),
        "proxy_status" => Ok(ops::app::proxy_status(c)),

        // ---------------- 下载任务
        "probe_link" => j(ops::tasks::probe_link(c, &a.req::<String>("url")?).await?),
        "add_job" => j(c.add(a.req::<AddRequest>("req")?)?),
        "job_action" => {
            c.act(a.req("id")?, a.req::<JobAction>("action")?)?;
            NONE
        }
        "set_variant" => {
            c.set_variant(a.req("id")?, a.req("idx")?)?;
            NONE
        }
        "choose_entries" => j(c.choose(a.req("id")?, &a.req::<Vec<String>>("ids")?)?),
        "pause_all" => {
            c.pause_all();
            NONE
        }
        "resume_all" => {
            c.resume_all();
            NONE
        }
        "take_sniffed" => {
            c.take_sniffed(&a.req::<String>("url")?);
            NONE
        }

        // ---------------- 预设
        "set_presets" => {
            c.set_presets(a.req::<Vec<Preset>>("presets")?)?;
            NONE
        }
        "preset_check" => j(ops::app::preset_check(&a.req::<Preset>("preset")?)),
        "preset_trial" => {
            let api2 = api.clone();
            j(ops::tasks::preset_trial(c, a.req("preset")?, a.opt("asset_id")?, move |task, step| api2.push(ops::tasks::preset_step_event(task, step))).await?)
        }

        // ---------------- 后台任务
        "task_cancel" => {
            let id: u64 = a.req("id")?;
            let ok = c.cancel_task(id);
            tracing::info!("取消后台任务 {id}：{}", if ok { "已取消" } else { "已经结束了" });
            j(ok)
        }
        "task_convert" => j(ops::tasks::convert(c, a.req("id")?, a.req("format")?, a.opt("height")?, a.opt("quality")?).await?),
        "task_subtitle" => {
            // embed：track（字幕轨）/ burn（烧进画面）/ none；旧的调用只给 burn（2026-12-17）
            let embed: Option<String> = a.opt("embed")?;
            let style: Option<String> = a.opt("style")?;
            let how = captae_core::subtitle::Embed::from_args(a.opt("burn")?.unwrap_or(false), embed.as_deref());
            j(ops::tasks::subtitle(c, a.req("id")?, a.req::<SubOpts>("opts")?, how, captae_core::subtitle::SubStyle::parse(style.as_deref())).await?)
        }
        "task_trim" => j(ops::tasks::trim(c, a.req("id")?, a.req::<TrimOpts>("opts")?).await?),
        "task_cut_lines" => j(ops::tasks::cut_lines(c, a.req::<Vec<LineCut>>("lines")?).await?),
        "task_concat" => j(ops::tasks::concat(c, a.req("ids")?).await?),

        // ---------------- 素材库
        "library_count" => j(c.lib.count()?),
        "library_query" => {
            let q = a.req::<Query>("q")?;
            j(off_thread(c, move |c| ops::library::query(c, &q)).await??)
        }
        "library_get" => j(c.lib.get(a.req("id")?)?),
        "library_tags" => j(ops::library::tags(c, a.req("id")?, a.opt("add")?, a.opt("remove")?)?),
        "library_remove" => {
            ops::library::remove(c, a.req("id")?)?;
            NONE
        }
        "library_remove_missing" => {
            let ids = a.req::<Vec<i64>>("ids")?;
            j(off_thread(c, move |c| ops::library::remove_missing(c, &ids)).await?)
        }
        "library_cues" => j(ops::library::cues(c, a.req("id")?, a.opt::<String>("lang")?.as_deref())?),
        "library_cues_search" => j(ops::library::cues_search(c, &a.req::<String>("q")?, a.opt("per")?, a.opt("kind")?)?),
        "library_find_url" => j(ops::library::find_url(c, &a.req::<String>("url")?)?),
        "library_import" => {
            let paths: Vec<PathBuf> = a.req("paths")?;
            let api2 = api.clone();
            let r = ops::library::import(c, &paths, move |done, total| api2.push(json!({"type": "import", "done": done, "total": total})), |_| {}).await?;
            j(r)
        }
        "library_frames" => j(ops::library::frames(c, a.req("id")?, a.opt("n")?).await?),
        "library_waveform" => j(ops::edit::waveform(c, a.req("id")?, a.opt("n")?, a.opt("from")?, a.opt("to")?).await?),
        "subtitle_tracks" => j(ops::library::subtitle_tracks(c, a.req("id")?, a.opt("refresh")?.unwrap_or(false)).await?),
        "site_snapshot" => j(ops::library::site_snapshot(c, a.req("id")?)?.map(|p| p.display().to_string())),

        // ---------------- 简单剪辑：剪辑方案、按方案导出、时间轴的关键帧和小图
        "edl_get" => j(ops::edit::edl_get(c, a.req("id")?)?),
        "edl_set" => j(ops::edit::edl_set(c, a.req("id")?, a.req::<captae_core::edl::Edl>("edl")?)?),
        "task_export_edl" => j(ops::edit::export_edl(c, a.req("id")?, a.opt::<captae_core::edl_export::ExportOpts>("opts")?.unwrap_or_default()).await?),
        "library_keyframes" => j(ops::edit::keyframes(c, a.req("id")?, a.opt("from")?, a.opt("to")?).await?),
        "library_frames_at" => j(ops::edit::frames_at(c, a.req("id")?, a.opt("from")?, a.opt("to")?, a.opt("n")?, a.opt("lane")?).await?),

        // ---------------- 分类
        "library_categories" => j(ops::category::list(c)?),
        "category_save" => j(ops::category::save(c, a.opt("id")?, &a.req::<String>("name")?, a.opt::<String>("desc")?.as_deref())?),
        "category_delete" => {
            ops::category::delete(c, a.req("id")?)?;
            NONE
        }
        "category_merge" => {
            ops::category::merge(c, a.req("from")?, a.req("into")?)?;
            NONE
        }
        "category_reorder" => {
            ops::category::reorder(c, &a.req::<Vec<i64>>("ids")?)?;
            NONE
        }
        "asset_set_category" => {
            ops::category::set(c, &a.req::<Vec<i64>>("ids")?, a.opt("cat")?)?;
            NONE
        }
        "categorize_estimate" => j(ops::category::estimate(c)?),
        "categorize_propose" => j(ops::category::propose(c).await?),
        "categorize_apply" => j(ops::category::apply(c, &a.req::<Vec<captae_core::categorize::Edit>>("edits")?)?),
        "categorize_discard" => {
            ops::category::discard(c);
            NONE
        }
        "categorize_rest" => j(ops::category::rest(c).await?),
        "ai_tags_clear" => j(ops::category::ai_tags_clear(c)?),
        "llm_test" => j(ops::category::llm_test(c).await?),

        // ---------------- 订阅
        "subs_list" => j(ops::subs::list(c)?),
        "sub_add" => j(ops::subs::add(c, &a.req::<String>("url")?, a.opt::<String>("mode")?.as_deref(), a.opt::<String>("fmt")?.as_deref()).await?),
        "sub_update" => j(ops::subs::update(c, a.req("id")?, a.opt::<String>("mode")?.as_deref(), a.opt::<String>("fmt")?.as_deref())?),
        "sub_remove" => j(ops::subs::remove(c, a.req("id")?)?),
        "sub_check" => j(ops::subs::check(c, a.opt("id")?).await?),
        "sub_item" => j(ops::subs::item(c, a.req("id")?, &a.req::<String>("act")?)?),

        // ---------------- 登录状态
        "login_sites" => j(ops::login::sites(c, api.0.jar.as_deref()).await),
        "login_logout" => j(ops::login::logout(c, api.0.jar.as_deref(), &a.req::<String>("site")?).await?),

        // ---------------- 搜画面
        "library_frames_search" => j(ops::vision::frames_search(c, &a.req::<String>("q")?, a.opt("kind")?, a.opt("per")?).await?),
        "frame_index_status" => j(ops::vision::status(c)),
        "frame_index_set" => j(ops::vision::set(c, &a.req::<String>("action")?, a.opt("on")?)?),

        // 表里登记了、这里没接上：是写漏了（tests.rs 的 every_command_is_wired 会查出来）
        other => Err(Fail::not_allowed(other)),
    }
}
