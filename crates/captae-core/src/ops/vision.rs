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
        // 要下多少跟着这个平台用的精度走（macOS 是 int8 的 412 MB，Linux、Windows 是 fp16 的 785 MB）
        let bytes = crate::vision::manifest::Manifest::builtin().bytes();
        assert_eq!((st.model.name.as_str(), st.model.bytes), ("SigLIP 2 base", bytes));
        assert_eq!(bytes, if crate::vision::Precision::current() == crate::vision::Precision::Int8 { 412_354_647 } else { 785_264_785 });
        assert!(st.model.unusable.is_none() && serde_json::to_value(&st).unwrap()["model"].get("unusable").is_none());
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
        let size = format!("{} MB", crate::vision::manifest::Manifest::builtin().bytes() / 1_000_000);
        let want: &[&str] = if cfg!(feature = "vision") && vision::available(&c) { &["isn't downloaded yet", &size, "Settings"] } else { &["isn't available in this build"] };
        assert!(r["note"].as_str().is_some_and(|n| want.iter().all(|w| n.contains(w))), "{r}");
        assert!(call(json!({})).await.unwrap_err().to_string().contains("BAD_ARGS"));
        set(&c, "enable", Some(false)).unwrap();
        // 这台机器上算不了（Linux 上没装 ONNX Runtime 的库，比如 CI 的 Ubuntu）时先说的是「这个版本搜不了」，轮不到「关着」那一句
        if cfg!(feature = "vision") && vision::available(&c) {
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

    /// 模型自检没过：状态里有一句原因，不建索引、不出画面结果；结论是读记录得来的，没有重算（这里的「模型」是空文件，真去算的话会变成「没做成」）
    #[tokio::test]
    async fn a_failed_self_check_is_explained_and_nothing_runs() {
        use crate::vision::{manifest, selfcheck, Precision};
        let dir = tempfile::tempdir().unwrap();
        let c = core(dir.path()).await;
        add(&c, "video", "a.mp4");
        let md = vision::model_dir(&c);
        manifest::fake_ready(&md, &manifest::Manifest::builtin());
        assert!(status(&c).model.have && status(&c).model.unusable.is_none(), "还没自检过：先不说用不了");
        let record = |runtime: &str, ok: bool| {
            let key = selfcheck::Key { model: Precision::current().model().into(), runtime: runtime.into(), ready_at: manifest::ready_at(&md) };
            selfcheck::forget(&md);
            selfcheck::ensure(&md, &key, || Ok(if ok { selfcheck::Scores { image: 0.999, text: 0.999 } } else { selfcheck::Scores { image: 0.71, text: 0.97 } })).unwrap()
        };
        // 上次记下的是「没过」：一打开状态里就有那句话（先照记录显示），队列不动
        record("别的版本的运行库", false);
        let st = status(&c);
        let why = st.model.unusable.clone().expect("状态里要说用不了");
        assert!(why.contains("自检没过") && why.contains("0.71") && why.contains("0.97"), "{why}");
        assert_eq!(serde_json::to_value(&st).unwrap()["model"]["unusable"], json!(why));
        assert!(st.model.have && st.enabled && !crate::vision::index::runnable(&c) && !vision::usable(&c));
        // 别的精度、重新下过的模型留下的记录不作数
        let other = Precision::ALL.into_iter().find(|p| *p != Precision::current()).unwrap();
        std::fs::write(md.join("selfcheck.json"), serde_json::to_vec(&selfcheck::Record { model: other.model().into(), ..selfcheck::load(&md).unwrap() }).unwrap()).unwrap();
        assert!(status(&c).model.unusable.is_none());

        // 下面要真的走到运行库（不带 vision 特性、Linux 上没有运行库时走不到）
        #[cfg(feature = "vision")]
        if vision::available(&c) {
            let runtime = crate::vision::model::Embedder::new(crate::vision::model::Files::in_dir(&md, Precision::current()), vec![]).runtime();
            if let Ok(runtime) = runtime {
                assert!(!runtime.is_empty());
                // 运行库没换、记的是「没过」：不重算，照样不过；搜画面回空的结果和原因，不报错
                record(&runtime, false);
                let c = core(dir.path()).await;
                assert!(!vision::ensure_checked(&c).await && !vision::usable(&c) && !crate::vision::index::runnable(&c));
                let f = frames_search(&c, "a rocket launch", None, None).await.unwrap();
                assert_eq!((f.total, f.groups.len()), (0, 0));
                assert!(f.status.model.unusable.as_deref().is_some_and(|w| w.contains("自检没过")), "{:?}", f.status.model);
                assert_eq!(vision::embedder(&c).unwrap().loaded(), (false, false), "有记录就不该把模型加载起来再算一遍");
                // AI 助手那边也有一句说明
                let r = crate::agent::call(&c, "test", "search_frames", json!({"q": "a rocket launch"})).await.unwrap();
                assert!(r["note"].as_str().is_some_and(|n| n.contains("self-check")), "{r}");
                // 运行库没换、记的是「过了」：不重算，能用
                record(&runtime, true);
                let c = core(dir.path()).await;
                assert!(vision::ensure_checked(&c).await && vision::usable(&c) && crate::vision::index::runnable(&c));
                assert!(status(&c).model.unusable.is_none());
                assert_eq!(vision::embedder(&c).unwrap().loaded(), (false, false));
                // 运行库换了版本：旧结论不作数，重做。这里的模型是空文件，加载不了：说「没做成」，不建索引，也不往记录里写
                record("别的版本的运行库", true);
                let c = core(dir.path()).await;
                assert!(!vision::ensure_checked(&c).await && !crate::vision::index::runnable(&c));
                assert!(status(&c).model.unusable.as_deref().is_some_and(|w| w.contains("自检没做成")), "{:?}", status(&c).model);
                assert_eq!(selfcheck::load(&md).unwrap().runtime, "别的版本的运行库", "没做成的不记");
                // 删掉模型：记录和结论一起忘掉
                set(&c, "delete", None).unwrap();
                assert!(selfcheck::load(&md).is_none() && !status(&c).model.have && status(&c).model.unusable.is_none());
            }
        }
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
