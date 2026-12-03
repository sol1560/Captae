//! 素材库的分类和「用 AI 整理」。逻辑在核心库的 `ops::category`，这里只是 Tauri 命令的封装。

use crate::{e, App, R};
use captae_core::categorize::{self, Edit};
use captae_core::ops::category as ops;
use serde_json::Value;
use tauri::State;

/// 全部分类（各带条数）和未分类的条数
#[tauri::command]
pub fn library_categories(app: State<App>) -> R<Value> {
    ops::list(&app.core).map_err(e)
}

/// 新建（不带 id）或改名、改说明。用户建的、用户改过名的都算用户的：重新整理时留着
#[tauri::command]
pub fn category_save(app: State<App>, id: Option<i64>, name: String, desc: Option<String>) -> R<i64> {
    ops::save(&app.core, id, &name, desc.as_deref()).map_err(e)
}

/// 删掉分类，里面的素材放回未分类
#[tauri::command]
pub fn category_delete(app: State<App>, id: i64) -> R<()> {
    ops::delete(&app.core, id).map_err(e)
}

#[tauri::command]
pub fn category_merge(app: State<App>, from: i64, into: i64) -> R<()> {
    ops::merge(&app.core, from, into).map_err(e)
}

#[tauri::command]
pub fn category_reorder(app: State<App>, ids: Vec<i64>) -> R<()> {
    ops::reorder(&app.core, &ids).map_err(e)
}

/// 用户亲手把素材放进分类（cat 为空 = 未分类）：之后自动整理不再动它们
#[tauri::command]
pub fn asset_set_category(app: State<App>, ids: Vec<i64>, cat: Option<i64>) -> R<()> {
    ops::set(&app.core, &ids, cat).map_err(e)
}

/// 开始整理前：会发多少条、发给谁、大约多少 token
#[tauri::command]
pub fn categorize_estimate(app: State<App>) -> R<categorize::Estimate> {
    ops::estimate(&app.core).map_err(e)
}

/// 整理（后台任务，kind = categorize，进度走 task 事件）：返回提议，用户确认前不改素材库
#[tauri::command]
pub async fn categorize_propose(st: State<'_, App>) -> R<Value> {
    ops::propose(&st.core).await.map_err(e)
}

/// 用户确认了提议（edits：改名、合并、删掉）
#[tauri::command]
pub fn categorize_apply(app: State<App>, edits: Vec<Edit>) -> R<categorize::Applied> {
    ops::apply(&app.core, &edits).map_err(e)
}

/// 不要这次的提议了
#[tauri::command]
pub fn categorize_discard(app: State<App>) {
    ops::discard(&app.core);
}

/// 「给未分类的归类」：只往已有的分类里放（后台任务）
#[tauri::command]
pub async fn categorize_rest(st: State<'_, App>) -> R<Value> {
    ops::rest(&st.core).await.map_err(e)
}

/// 清掉所有 AI 加的标签
#[tauri::command]
pub fn ai_tags_clear(app: State<App>) -> R<u64> {
    ops::ai_tags_clear(&app.core).map_err(e)
}

/// 设置里的「测试连接」：通了没有、能不能看图（记进设置的 llmVision）
#[tauri::command]
pub async fn llm_test(st: State<'_, App>) -> R<Value> {
    ops::llm_test(&st.core).await.map_err(e)
}
