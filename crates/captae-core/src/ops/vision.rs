//! 搜画面的三条命令：按一句话查画面、读状态、开关和几个动作。算法在 [`crate::vision`]，这里只是各个入口共用的那一层。

use crate::vision::{self, Found, Status};
use crate::Core;
use anyhow::Result;
use serde_json::Value;

/// `library_frames_search`：搜索结果里「画面相近的」那一组。按素材分组，每条素材给分数最高的 `per` 帧（默认 6，最多 24）、按时间排，
/// 另报这条素材里还有几帧；`total` 是过了两道门的帧数。`kind`：素材库顶上的类型筛选（video / image；别的类型回空）。
/// 回的 `status` 是当时的状态：模型没下、正在下、素材还没看完时，界面在这一组的位置上显示一行状态。
/// 模型没下、开关关着都不报错（`groups` 是空的）；标题和字幕不靠它，照常能搜
pub async fn frames_search(core: &Core, q: &str, kind: Option<String>, per: Option<usize>) -> Result<Found> {
    vision::find(core, q, kind.as_deref().filter(|k| !k.is_empty()), per.unwrap_or(vision::search::PER_ASSET)).await
}

/// `frame_index_status`：搜画面的状态（设置里的「搜索」一组）
pub fn status(core: &Core) -> Status {
    vision::status(core)
}

/// `frame_index_set`：`action` 是 enable / pause（带 `on`）、download（开始下模型，马上回来）、cancel（取消下载）、
/// delete（删掉模型）、rebuild（清掉记下的画面，从头再看）。回动作以后的状态，同时发 `frame_index` 事件
pub fn set(core: &Core, action: &str, on: Option<bool>) -> Result<Status> {
    vision::set(core, action, on)
}

/// 搜画面的结果给手机看的样子：素材里没有电脑上的路径（同 [`super::lan::strip_asset`]），每一帧只留第几秒和分数、去掉小图在电脑上的路径。
/// 手机要小图的话以后按「素材编号 + 第几毫秒」另外取（`captae-remote` 这一阶段还没有这个接口）
pub fn strip_for_lan(v: &mut Value) {
    if let Some(groups) = v.get_mut("groups").and_then(Value::as_array_mut) {
        for g in groups {
            if let Some(a) = g.get_mut("asset") {
                super::lan::strip_asset(a);
            }
            for h in g.get_mut("hits").and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(o) = h.as_object_mut() {
                    o.remove("thumb");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision::index::tests::{add, core, use_fake, Fake, FAST};
    use serde_json::json;

    #[tokio::test]
    async fn status_and_actions_without_a_model() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        add(&c, "video", "a.mp4");
        let st = status(&c);
        // 桌面端：没设过就是开着的，但模型没下，什么都没看
        assert!(st.enabled && !st.model.have && st.model.downloading.is_none() && !st.paused);
        assert_eq!((st.indexed, st.total, st.frames), (0, 1, 0));
        assert_eq!((st.model.name.as_str(), st.model.bytes), ("SigLIP 2 base", 412_354_647));
        // 没模型时搜：不报错，回空的结果和状态
        let f = frames_search(&c, "有猫的镜头", None, None).await.unwrap();
        assert_eq!((f.total, f.groups.len(), f.status.model.have), (0, 0, false));
        // 开关、暂停记得住
        assert!(!set(&c, "enable", Some(false)).unwrap().enabled);
        assert!(set(&c, "enable", Some(true)).unwrap().enabled);
        assert!(set(&c, "pause", Some(true)).unwrap().paused);
        assert!(!set(&c, "pause", Some(false)).unwrap().paused);
        assert!(set(&c, "nope", None).is_err());
        // 取消、删掉模型：没有在下、没有模型时也不报错
        set(&c, "cancel", None).unwrap();
        set(&c, "delete", None).unwrap();
    }

    /// AI 助手的 search_frames：模型没下、开关关着时不报错，回一句说明；有结果时照 search_cues 的样子回
    #[tokio::test]
    async fn the_assistant_tool_explains_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let id = add(&c, "video", "a.mp4");
        let call = |args: serde_json::Value| crate::agent::call(&c, "test", "search_frames", args);
        let r = call(json!({"q": "a cat on a sofa"})).await.unwrap();
        assert_eq!((r["frames"].as_u64(), r["items"].as_u64(), r["results"].as_array().map(Vec::len)), (Some(0), Some(0), Some(0)), "{r}");
        // 带 vision 特性编的：说模型还没下；不带的（captae-api 单独测时）：说这个版本搜不了
        let want: &[&str] = if cfg!(feature = "vision") { &["isn't downloaded yet", "412 MB", "Settings"] } else { &["isn't available in this build"] };
        assert!(r["note"].as_str().is_some_and(|n| want.iter().all(|w| n.contains(w))), "{r}");
        assert!(call(json!({})).await.unwrap_err().to_string().contains("BAD_ARGS"));
        set(&c, "enable", Some(false)).unwrap();
        if cfg!(feature = "vision") {
            assert!(call(json!({"q": "x"})).await.unwrap()["note"].as_str().unwrap().contains("turned off"));
        }
        set(&c, "enable", Some(true)).unwrap();
        // 有了「模型」（测试里是假的那一步）、看完以后：没有 note 了（假的那一步算不了文字向量，这里只看状态这一半）
        use_fake(&c, Fake::new(2, 0));
        let h = crate::vision::index::spawn_with(c.clone(), FAST);
        for _ in 0..300 {
            if status(&c).indexed == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        h.abort();
        let st = status(&c);
        assert_eq!((st.indexed, st.total, st.frames), (1, 1, 2));
        assert!(c.lib.get(id).unwrap().is_some());
        // 工具在清单里，是只读的
        let t = crate::agent::TOOLS.iter().find(|t| t.name == "search_frames").unwrap();
        assert!(t.read_only && (t.schema)()["required"] == json!(["q"]));
    }

    #[tokio::test]
    async fn server_mode_is_off_until_turned_on() {
        let dir = tempfile::tempdir().unwrap();
        let c = Core::open_server(crate::Options { paths: crate::Paths::portable(dir.path()), sidecar_dir: None, restore: false }, std::sync::Arc::new(crate::tools::DesktopRunner)).await.unwrap();
        assert!(!status(&c).enabled, "服务器上默认关");
        assert!(set(&c, "enable", Some(true)).unwrap().enabled);
    }

    #[tokio::test]
    async fn lan_shape_has_no_paths() {
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        let id = add(&c, "video", "a.mp4");
        use_fake(&c, Fake::new(2, 0));
        let h = crate::vision::index::spawn_with(c.clone(), FAST);
        for _ in 0..300 {
            if status(&c).indexed == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        h.abort();
        let f = crate::vision::find_by_vector(&c, status(&c), &Fake::vec(id, 1), crate::vision::search::Lang::En, None, 6);
        let mut v = serde_json::to_value(&f).unwrap();
        assert!(v["groups"][0]["asset"]["path"].is_string() && v["groups"][0]["hits"][0]["thumb"].is_string());
        assert_eq!(v["groups"][0]["hits"][0]["at"], json!(30.0));
        strip_for_lan(&mut v);
        let g = &v["groups"][0];
        assert!(g["asset"].get("path").is_none() && g["hits"][0].get("thumb").is_none(), "{v}");
        assert_eq!((g["asset"]["id"].as_i64(), g["hits"][0]["at"].as_f64()), (Some(id), Some(30.0)));
        assert!(!v.to_string().contains(dir.path().to_str().unwrap()), "回给手机的东西里不该有电脑上的路径：{v}");
    }
}
