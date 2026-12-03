//! 素材库的播放器（1.0）：macOS 上用 libmpv，画面是主窗口 webview 下面的原生层（native.m），控制条是网页画的。
//!
//! 页面调的命令都在这个文件里：`player_open`、`player_close`、`player_cmd`、`player_rect`、`player_shot`。它们只有桌面端有，
//! 不进 HTTP 接口（`crates/captae-api/src/table.rs` 的 `ELSEWHERE`：网页版用浏览器的 `<video>`）。
//! 状态由后端推给页面（事件 `captae://player`，[`Snapshot`]）：时长、帧率、位置、暂停、轨道、跳转完没完成。位置一秒最多推十次，不每帧推
//! （S1 实测每帧推要占掉 WebKit 那头一个核的 4–10%）。
//!
//! 和 Tauri、mpv 都无关的部分（按素材查路径、能不能放、外挂字幕、轨道的叫法、截下来的一帧进素材库）在核心库 `captae_core::ops::player`。
//!
//! Windows、Linux 这一版没有原生画面层：`player_open` 回 `status: "cant"`，页面在这两个系统上本来也不调它，用系统的 `<video>`
//! （`apps/desktop/src/pages/library/player/state.ts`）。设计和实测的数见 docs/DESIGN.md 第 9.4 节。

use super::{e, App, R};
use captae_core::ops::player::{AudioTrack, SubTrack};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod mpv;

/// `player_open` 的结果（界面那头是 `player/model.ts` 的 `PlayerInfo`）
#[derive(Debug, Clone, Serialize, Default)]
pub struct Info {
    /// ready：第一帧已经出来了；cant：这台电脑上没法在这里播放（没有 libmpv、文件读不了）
    pub status: &'static str,
    /// video / audio（纯音频没有原生画面层，只出声音）
    pub kind: &'static str,
    pub dur: f64,
    pub subs: Vec<SubTrack>,
    pub audio: Vec<AudioTrack>,
    pub sid: Option<i64>,
    pub aid: Option<i64>,
    /// 一秒几帧；纯音频或者读不到时没有
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    /// cant 时的原因（写日志、排查用，界面上只显示固定的那句话）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Info {
    pub(crate) fn cant(kind: &'static str, dur: f64, reason: String) -> Info {
        Info { status: "cant", kind, dur, reason: Some(reason), ..Default::default() }
    }
}

/// 推给页面的状态（事件 `captae://player`）
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Serialize, Default)]
pub struct Snapshot {
    /// 哪条素材
    pub id: i64,
    pub dur: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    pub pos: f64,
    pub paused: bool,
    pub speed: f64,
    /// 0–100
    pub volume: f64,
    pub muted: bool,
    pub sid: Option<i64>,
    pub aid: Option<i64>,
    pub subs: Vec<SubTrack>,
    pub audio: Vec<AudioTrack>,
    /// 跳转还没完成（等 mpv 的 playback-restart）
    pub seeking: bool,
    /// 播到头了，停在最后一帧
    pub ended: bool,
    /// 第几次「画面到了」（mpv 的 playback-restart）：页面靠它知道某一次跳转做完了
    pub restarts: u64,
}

/// `player_cmd` 的一条操作
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Cmd {
    /// 播放 / 暂停
    Pause { on: bool },
    /// 跳到某一秒。exact = false：按关键帧跳（拖进度条的过程中，快）；true：精确到那一帧（松手时、点一下、键盘）
    Seek { to: f64, exact: bool },
    /// 往后（正数）或往前（负数）走几帧，走完停着
    Step { frames: i32 },
    Speed { v: f64 },
    /// 0–100
    Volume { v: f64 },
    Mute { on: bool },
    /// 选字幕轨；null 是关掉
    Sid { id: Option<i64> },
    Aid { id: i64 },
    /// 控制条出来时字幕往上让多少（占画面高度的几分之几，0 是放回原位）
    SubLift { frac: f64 },
    /// 排查用：mpv 的版本、硬解、掉帧数、画了多少次、原生视图在哪
    Info,
    /// 只在调试版里管用：这个点（网页坐标）上最上面的原生视图是哪个类（验证鼠标归网页、不归画面层）。正式版回 null
    Hit { x: f64, y: f64 },
    /// 只在调试版里管用：用 ms 毫秒一步步把主窗口内容区改到这么大（模拟拖窗口边，量位置同步用）。正式版什么都不做
    TestWindow { w: f64, h: f64, ms: u64 },
    /// 只在调试版里管用：合成一次鼠标按下（kind 0）或抬起（1）直接交给 webview，不动真的鼠标（验证控制条浮在画面上能点）
    TestMouse { kind: i32, x: f64, y: f64 },
    /// 只在调试版里管用：把主窗口最小化 / 放回来（验证窗口看不见时停下、看得见了接着播）
    TestMini { on: bool },
}

/// 播放器的状态，交给 Tauri 管（`app.manage`）
pub struct Player {
    #[cfg(target_os = "macos")]
    mac: mac::Mac,
}

impl Player {
    pub fn new(app: &tauri::AppHandle) -> Player {
        #[cfg(not(target_os = "macos"))]
        let _ = app;
        Player {
            #[cfg(target_os = "macos")]
            mac: mac::Mac::new(app.clone()),
        }
    }
}

/// 调试版的测试开关 CAPTAE_TEST_NO_ACTIVATE（窗口显示出来但不抢焦点）：要在应用启动之前调，main 一开头。正式版里是空的
pub fn before_launch() {
    #[cfg(all(debug_assertions, target_os = "macos"))]
    mac::debug_before_launch();
}

/// 启动时调一次（主线程）：核对主窗口的 webview 是不是照旧不画背景。见 [`mac::check_webview`]
pub fn init(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    mac::check_webview(app);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// 退出时调（主线程，`RunEvent::Exit`）：摘掉原生画面层、让 mpv 退出、等事件线程结束再销毁
pub fn shutdown(app: &tauri::AppHandle) {
    use tauri::Manager;
    #[cfg(target_os = "macos")]
    if let Some(p) = app.try_state::<Player>() {
        p.mac.shutdown();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app.try_state::<Player>();
}

/// 打开一条素材：`at` 从第几秒开始，`play` 打开以后直接播（不给就停在那一帧）。出了第一帧才回来。
/// 这条素材已经开着时不重新加载（右栏的小预览放大成整页，是同一个播放器换位置）：给了 `at` 就跳过去，给了 `play` 就接着播
#[tauri::command]
pub async fn player_open(app: State<'_, App>, player: State<'_, Player>, id: i64, at: Option<f64>, play: Option<bool>) -> R<Info> {
    let src = captae_core::ops::player::source(&app.core, id).map_err(e)?;
    #[cfg(target_os = "macos")]
    {
        player.mac.open(src, at, play).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&player, at, play);
        Ok(Info::cant(src.kind, src.asset.duration.unwrap_or(0.0), "这个系统上这一版没有原生播放器".into()))
    }
}

/// 关掉：停止播放、放掉文件，原生画面层藏起来（mpv 留着，下次打开快）
#[tauri::command]
pub async fn player_close(player: State<'_, Player>) -> R<()> {
    #[cfg(target_os = "macos")]
    player.mac.close();
    #[cfg(not(target_os = "macos"))]
    let _ = &player;
    Ok(())
}

/// 播放暂停、跳转、逐帧、倍速、音量、静音、选轨道（[`Cmd`]）。只有 `info` 有返回值
#[tauri::command]
pub async fn player_cmd(player: State<'_, Player>, cmd: Cmd) -> R<Value> {
    #[cfg(target_os = "macos")]
    {
        player.mac.cmd(cmd)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&player, cmd);
        Ok(Value::Null)
    }
}

/// 页面报画面那一块现在在哪（视口左上角为原点，CSS 像素；`vh` 是页面的 innerHeight）。宽或高是 0 就把原生层藏起来。
/// 同步命令：Tauri 在主线程上跑它，正好直接改视图的位置，不用再转一道
#[tauri::command]
pub fn player_rect(player: State<Player>, x: f64, y: f64, w: f64, h: f64, vh: f64) {
    #[cfg(target_os = "macos")]
    player.mac.set_rect(x, y, w, h, vh);
    #[cfg(not(target_os = "macos"))]
    let _ = (&player, x, y, w, h, vh);
}

/// 截现在这一帧（不带字幕），存成 PNG 放进素材库、挂在这条素材下面。回 `{path, assetId}`
#[tauri::command]
pub async fn player_shot(handle: tauri::AppHandle, app: State<'_, App>, player: State<'_, Player>, id: i64) -> R<Value> {
    #[cfg(target_os = "macos")]
    {
        let a = captae_core::ops::asset(&app.core, id).map_err(e)?;
        let pos = player.mac.position_of(id).ok_or_else(|| captae_core::tr!("这条素材没有在播放"))?;
        let file = captae_core::ops::player::shot_path(&app.core, &a, pos);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(e)?;
        }
        player.mac.screenshot(file.clone()).await?;
        let r = captae_core::ops::player::shot_done(&app.core, id, &file).await.map_err(e)?;
        // 新素材所在的文件夹放行（页面要用 asset 协议读这张图）
        if let Ok(Some(n)) = r["assetId"].as_i64().map(|nid| app.core.lib.get(nid)).transpose() {
            crate::asset_scope::allow_assets(&handle, n.iter());
        }
        app.core.emit_library();
        Ok(r)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&handle, &app, &player, id);
        Err(captae_core::tr!("这条素材没有在播放"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 页面发来的操作照这个样子解析（`player/state.ts` 里就是这么写的）
    #[test]
    fn cmd_shapes() {
        let c: Cmd = serde_json::from_value(serde_json::json!({"op": "seek", "to": 12.5, "exact": true})).unwrap();
        assert!(matches!(c, Cmd::Seek { to, exact: true } if to == 12.5));
        let c: Cmd = serde_json::from_value(serde_json::json!({"op": "sid", "id": null})).unwrap();
        assert!(matches!(c, Cmd::Sid { id: None }));
        let c: Cmd = serde_json::from_value(serde_json::json!({"op": "subLift", "frac": 0.2})).unwrap();
        assert!(matches!(c, Cmd::SubLift { .. }));
        assert!(serde_json::from_value::<Cmd>(serde_json::json!({"op": "nope"})).is_err());
        // 放不了时的样子：界面只看 status
        let v = serde_json::to_value(Info::cant("video", 3.0, "x".into())).unwrap();
        assert_eq!((v["status"].as_str(), v["kind"].as_str(), v["sid"].is_null(), v.get("fps").is_none()), (Some("cant"), Some("video"), true, true));
    }
}
