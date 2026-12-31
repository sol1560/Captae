//! 素材库的分类和「用 AI 整理」（categorize.rs、library.rs 的分类部分）。

use crate::categorize::{self, Applied, Edit, Estimate};
use crate::{tr, Core};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

/// `library_categories`：全部分类（各带条数）和未分类的条数：`{items, none}`
pub fn list(core: &Core) -> Result<Value> {
    let (items, none) = core.lib.categories()?;
    Ok(json!({"items": items, "none": none}))
}

/// `category_save`：新建（不带 id）或改名、改说明，回分类的编号。用户建的、用户改过名的都算用户的：重新整理时留着
pub fn save(core: &Core, id: Option<i64>, name: &str, desc: Option<&str>) -> Result<i64> {
    let lib = &core.lib;
    let id = match id {
        Some(id) => {
            let (cats, _) = lib.categories()?;
            let cur = cats.iter().find(|c| c.id == id).ok_or_else(|| anyhow!(tr!("这个分类已经不在了")))?;
            let renamed = cur.name != name.trim();
            lib.update_category(id, renamed.then_some(name), desc, renamed.then_some("user"))?;
            id
        }
        None => lib.add_category(name, desc.unwrap_or(""), "user")?,
    };
    core.emit_library();
    Ok(id)
}

/// `category_delete`：删掉分类，里面的素材放回未分类
pub fn delete(core: &Core, id: i64) -> Result<()> {
    core.lib.delete_category(id)?;
    core.emit_library();
    Ok(())
}

/// `category_merge`：把 `from` 并进 `into`
pub fn merge(core: &Core, from: i64, into: i64) -> Result<()> {
    core.lib.merge_category(from, into)?;
    core.emit_library();
    Ok(())
}

/// `category_reorder`：按 `ids` 的顺序排
pub fn reorder(core: &Core, ids: &[i64]) -> Result<()> {
    core.lib.reorder_categories(ids)?;
    core.emit_library();
    Ok(())
}

/// `asset_set_category`：用户亲手把素材放进分类（cat 为空 = 未分类）：之后自动整理不再动它们
pub fn set(core: &Core, ids: &[i64], cat: Option<i64>) -> Result<()> {
    core.lib.set_category(ids, cat, "user")?;
    core.emit_library();
    Ok(())
}

/// `categorize_estimate`：开始整理前：会发多少条、发给谁、大约多少 token
pub fn estimate(core: &Core) -> Result<Estimate> {
    categorize::estimate(core)
}

/// `categorize_propose`：整理（后台任务，kind = categorize，进度走 task 事件）：返回提议，用户确认前不改素材库
pub async fn propose(core: &Core) -> Result<Value> {
    let c2 = core.clone();
    core.run_task("categorize", tr!("用 AI 整理素材库"), None, |rep| async move { Ok(serde_json::to_value(categorize::propose(&c2, &rep).await?)?) }).await
}

/// `categorize_apply`：用户确认了提议（edits：改名、合并、删掉）
pub fn apply(core: &Core, edits: &[Edit]) -> Result<Applied> {
    categorize::apply(core, edits)
}

/// `categorize_discard`：不要这次的提议了
pub fn discard(core: &Core) {
    categorize::discard(core);
}

/// `categorize_rest`：「给未分类的归类」：只往已有的分类里放（后台任务），回 `{filed, none}`
pub async fn rest(core: &Core) -> Result<Value> {
    let c2 = core.clone();
    let r = core
        .run_task("categorize", tr!("给未分类的素材归类"), None, |rep| async move {
            let (filed, none) = categorize::file_items(&c2, &crate::library::Pick::Uncategorized, Some(&rep)).await?;
            Ok(json!({"filed": filed, "none": none}))
        })
        .await?;
    core.emit_library();
    Ok(r)
}

/// `ai_tags_clear`：清掉所有 AI 加的标签，回清了几个
pub fn ai_tags_clear(core: &Core) -> Result<u64> {
    let n = core.lib.clear_ai_tags()?;
    core.emit_library();
    Ok(n)
}

/// `llm_test`：设置里的「测试连接」：通了没有、能不能看图（记进设置的 llmVision）
pub async fn llm_test(core: &Core) -> Result<Value> {
    let s = core.settings();
    if crate::llm::missing_key(&s) {
        bail!(tr!("还没有填 AI 模型的密钥，在设置里填上"));
    }
    let llm = crate::llm::Llm::from_settings(&s).ok_or_else(|| anyhow!(tr!("先填上地址和模型名")))?;
    // 「AI 模型」的地址是主人自己在设置里填的（常是本机的 Ollama）：不过内网检查，和真正用它的时候（翻译、分类）一样
    let r = crate::llm::test(&core.http_trusted(), &llm).await?;
    core.patch_settings(&json!({"llmVision": if r.vision { "yes" } else { "no" }}))?;
    Ok(json!(r))
}
