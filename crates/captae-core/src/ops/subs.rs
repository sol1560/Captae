//! 订阅页用的操作（subs.rs）：都回订阅页要的整份（`subs_list` 的样子），页面拿到就换上。

use crate::subs;
use crate::Core;
use anyhow::Result;
use serde_json::Value;

/// `subs_list`
pub fn list(core: &Core) -> Result<Value> {
    subs::view(core)
}

/// `sub_add`：订阅一个频道、播放列表、播客或直播间：要联网读一次。`mode` 不给是只提醒（notify），`fmt` 不给是 best
pub async fn add(core: &Core, url: &str, mode: Option<&str>, fmt: Option<&str>) -> Result<Value> {
    subs::add(core, url, mode.unwrap_or("notify"), fmt.unwrap_or("best")).await?;
    // 也发一次 subs 事件：别的页面（侧栏）跟着更新。窗口在后台时 WebKit 会把页面的脚本停住，
    // 读频道要好几秒，回复到了也要等页面被叫醒才处理（「现在查一遍」有事件，所以没碰到）；发个事件页面就醒了
    subs::tell(core, vec![]);
    subs::view(core)
}

/// `sub_update`：改一个订阅的做法（只提醒 / 自动下载）和格式
pub fn update(core: &Core, id: i64, mode: Option<&str>, fmt: Option<&str>) -> Result<Value> {
    subs::update(core, id, mode, fmt)?;
    subs::view(core)
}

/// `sub_remove`
pub fn remove(core: &Core, id: i64) -> Result<Value> {
    subs::remove(core, id)?;
    subs::view(core)
}

/// `sub_check`：「现在查一遍」：给了 id 只查这一个，不给就全部订阅都查（一个一个来）。只提醒的查出新的照样发事件弹提示条；
/// 回复里多一个 `checked`（查了几个、几个新的、几个没查成），页面据此说一句
pub async fn check(core: &Core, id: Option<i64>) -> Result<Value> {
    let ids = match id {
        Some(i) => vec![i],
        None => subs::view(core)?["subs"].as_array().map(|l| l.iter().filter_map(|s| s["id"].as_i64()).collect()).unwrap_or_default(),
    };
    let (news, checked) = subs::check_many(core, &ids).await;
    subs::tell(core, news);
    let mut v = subs::view(core)?;
    v["checked"] = serde_json::to_value(checked).unwrap_or_default();
    Ok(v)
}

/// `sub_item`：订阅页上对一条做的事：download / skip / new / again（直播间：停了以后再录一段）
pub fn item(core: &Core, id: i64, act: &str) -> Result<Value> {
    subs::item_act(core, id, act)?;
    subs::view(core)
}
