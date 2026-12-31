//! 关主窗口时留在后台，和系统托盘图标（docs/DESIGN.md 14.9，GitHub issue #13）。
//!
//! 点关闭（窗口按钮、Alt+F4、⌘W、任务栏里的关闭）先看设置里的 `onClose`：
//! - 空：问一次，页面弹窗（shell/CloseAsk.tsx），选了以后默认记住；
//! - background：窗口藏起来，下载、订阅、录直播、浏览器插件照常；
//! - quit：退出，和 1.1.0 以前一样。
//!
//! 藏到哪里按系统分：Windows、Linux 收进托盘；Linux 的桌面没有托盘时（没装扩展的 GNOME）藏起来就找不回来了，改成最小化；
//! macOS 上图标还在程序坞里，点它窗口就回来（main.rs 的 `RunEvent::Reopen`），不另放菜单栏图标。
//! 真要退出：托盘菜单里的「退出 Captae」、⌘Q，走的是同一个退出流程（`RunEvent::Exit`）。

use crate::{show_main, App};
use serde_json::json;
#[cfg(not(target_os = "macos"))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, CloseRequestApi, Emitter, Manager, State};

/// 点了关闭以后做什么
#[derive(Debug, PartialEq, Clone, Copy)]
enum OnClose {
    Ask,
    Background,
    Quit,
}

impl OnClose {
    /// 不认得的值当成没选过
    fn of(v: &str) -> OnClose {
        match v {
            "background" => OnClose::Background,
            "quit" => OnClose::Quit,
            _ => OnClose::Ask,
        }
    }
}

/// 主窗口现在藏着没有。自己记，不问窗口：Linux 上显示、藏起要等 GTK 的下一轮才生效，刚做完就问，问到的还是旧的
#[cfg(not(target_os = "macos"))]
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// 正在问（从什么时候开始问的）
static ASKING: Mutex<Option<Instant>> = Mutex::new(None);

/// 问着的时候又点了一次关闭：刚问出来的那一下算连点，不理；再往后就退出，页面卡住、弹窗出不来时也关得掉
const DOUBLE_CLICK: Duration = Duration::from_millis(1000);

#[derive(Debug, PartialEq)]
enum Again {
    /// 还没问，去问
    First,
    /// 连点，不理
    Ignore,
    /// 不等回答了，退出
    Quit,
}

fn again(asked: Option<Duration>) -> Again {
    match asked {
        None => Again::First,
        Some(d) if d < DOUBLE_CLICK => Again::Ignore,
        Some(_) => Again::Quit,
    }
}

/// 主窗口要关了（main.rs 的 on_window_event）。不拦的话窗口照常关掉，也就是退出
pub fn close_requested(app: &AppHandle, api: &CloseRequestApi) {
    // 还没启动完：照旧关
    let Some(a) = app.try_state::<App>() else { return };
    match OnClose::of(&a.core.settings().on_close) {
        OnClose::Quit => {}
        OnClose::Background => {
            api.prevent_close();
            to_background(app);
        }
        OnClose::Ask => {
            let mut asking = ASKING.lock().unwrap();
            match again(asking.map(|t| t.elapsed())) {
                Again::Quit => return,
                Again::Ignore => return api.prevent_close(),
                Again::First => {}
            }
            *asking = Some(Instant::now());
            drop(asking);
            api.prevent_close();
            // 从任务栏、程序坞关的时候窗口可能最小化着，拿出来才看得到问的话
            show_main(app);
            let _ = app.emit("captae://event", json!({ "type": "close_ask", "tray": available() }));
        }
    }
}

/// 问完了。`choice`：background / quit，或者 cancel（窗口留着）；`remember`：记进设置，以后不再问
#[tauri::command]
pub fn close_choice(app: AppHandle, st: State<App>, choice: String, remember: bool) -> Result<(), String> {
    *ASKING.lock().unwrap() = None;
    let how = OnClose::of(&choice);
    if how == OnClose::Ask {
        return Ok(());
    }
    if remember {
        // 没存上不耽误这一次，下次再问
        if let Err(e) = st.core.patch_settings(&json!({ "onClose": choice })) {
            tracing::warn!("关窗口时做什么没有记住：{e}");
        }
    }
    if how == OnClose::Quit {
        app.exit(0);
    } else {
        to_background(&app);
    }
    Ok(())
}

/// 藏起主窗口，留在后台
fn to_background(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    // 页面把正在放的视频停下（窗口藏起来以后 <video> 照样出声）
    let _ = app.emit("captae://event", json!({ "type": "window_hidden" }));
    #[cfg(target_os = "macos")]
    if w.is_fullscreen().unwrap_or(false) {
        // 全屏时直接藏窗口，那块全屏空间会留下一片黑：先退出全屏，等系统的动画走完
        let _ = w.set_fullscreen(false);
        tauri::async_runtime::spawn(async move {
            for _ in 0..30 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if !w.is_fullscreen().unwrap_or(false) {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(800)).await;
            let _ = w.hide();
        });
        return;
    }
    if !available() {
        tracing::info!("这个桌面没有托盘：窗口最小化");
        let _ = w.minimize();
        return;
    }
    let _ = w.hide();
    moved(app, true);
}

/// 藏起来以后找不找得回来。macOS 有程序坞，Windows 一直有托盘
#[cfg(not(target_os = "linux"))]
fn available() -> bool {
    true
}

/// Linux：装着 appindicator 的库，桌面上又有地方放图标
#[cfg(target_os = "linux")]
fn available() -> bool {
    linux::library() && (linux::watcher() || linux::xembed())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::OnceLock;
    use webkit2gtk::gio;
    use webkit2gtk::glib::{ToVariant, VariantTy};

    /// 托盘图标靠它（libappindicator-sys 用到时才加载，找不到会 panic，所以先看一眼）。名字和它找的一样
    pub fn library() -> bool {
        static HAVE: OnceLock<bool> = OnceLock::new();
        *HAVE.get_or_init(|| {
            [c"libayatana-appindicator3.so.1", c"libappindicator3.so.1"].iter().any(|n| {
                // SAFETY：名字是以零结尾的常量；加载以后不卸，后面本来就要用它
                !unsafe { libc::dlopen(n.as_ptr(), libc::RTLD_LAZY) }.is_null()
            })
        })
    }

    /// 桌面认不认 StatusNotifierItem（KDE、装了 AppIndicator 扩展的 GNOME、多数面板）
    pub fn watcher() -> bool {
        let ask = || -> Option<bool> {
            let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
            let r = bus
                .call_sync(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "NameHasOwner",
                    Some(&("org.kde.StatusNotifierWatcher",).to_variant()),
                    Some(VariantTy::new("(b)").ok()?),
                    gio::DBusCallFlags::NONE,
                    500,
                    gio::Cancellable::NONE,
                )
                .ok()?;
            r.child_value(0).get::<bool>()
        };
        ask().unwrap_or(false)
    }

    /// 老式的 X11 托盘：没有上面那个时 appindicator 的库自己会退回它
    pub fn xembed() -> bool {
        use x11rb::protocol::xproto::ConnectionExt;
        // Wayland 里 GTK 不走 X11，退不回去
        if std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var("GDK_BACKEND").map_or(true, |v| !v.starts_with("x11")) {
            return false;
        }
        let ask = || -> Option<bool> {
            let (c, screen) = x11rb::connect(None).ok()?;
            let atom = c.intern_atom(true, format!("_NET_SYSTEM_TRAY_S{screen}").as_bytes()).ok()?.reply().ok()?.atom;
            Some(atom != x11rb::NONE && c.get_selection_owner(atom).ok()?.reply().ok()?.owner != x11rb::NONE)
        };
        ask().unwrap_or(false)
    }
}

/// 主窗口藏起来了、拿出来了（启动完也说一次）：托盘图标跟着看一眼
#[cfg(not(target_os = "macos"))]
pub fn moved(app: &AppHandle, hidden: bool) {
    HIDDEN.store(hidden, Ordering::SeqCst);
    sync(app);
}

#[cfg(target_os = "macos")]
pub fn moved(_app: &AppHandle, _hidden: bool) {}

/// 托盘图标该不该在：选了留在后台，或者窗口现在藏着（浏览器插件把 Captae 拉起来时一开始就藏着）
#[cfg(not(target_os = "macos"))]
pub fn sync(app: &AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(a) = h.try_state::<App>() else { return };
        let want = HIDDEN.load(Ordering::SeqCst) || OnClose::of(&a.core.settings().on_close) == OnClose::Background;
        if let Some(t) = h.tray_by_id(icon::ID) {
            let _ = t.set_visible(want);
        } else if want && available() {
            if let Err(e) = icon::build(&h) {
                tracing::warn!("托盘图标没有放上：{e}");
            }
        }
    });
}

#[cfg(target_os = "macos")]
pub fn sync(_app: &AppHandle) {}

/// 改了界面语言：菜单跟着换
#[cfg(not(target_os = "macos"))]
pub fn relabel(app: &AppHandle) {
    if let Some(t) = app.tray_by_id(icon::ID) {
        if let Err(e) = icon::menu(app).and_then(|m| t.set_menu(Some(m))) {
            tracing::warn!("托盘菜单没能按新的语言重建：{e}");
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod icon {
    use crate::show_main;
    use captae_core::tr;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use tauri::{AppHandle, Wry};

    pub const ID: &str = "captae";
    const OPEN: &str = "captae-tray-open";
    const QUIT: &str = "captae-tray-quit";

    pub fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
        Menu::with_items(
            app,
            &[
                &MenuItem::with_id(app, OPEN, tr!("打开 Captae§托盘菜单"), true, None::<&str>)?,
                &PredefinedMenuItem::separator(app)?,
                &MenuItem::with_id(app, QUIT, tr!("退出 Captae§托盘菜单"), true, None::<&str>)?,
            ],
        )
    }

    pub fn build(app: &AppHandle) -> tauri::Result<()> {
        let mut b = TrayIconBuilder::with_id(ID)
            .tooltip("Captae")
            .menu(&menu(app)?)
            // Windows：左键打开窗口，右键出菜单。Linux 上点哪个键都是菜单，由桌面定
            .show_menu_on_left_click(false)
            .on_menu_event(|app, ev| match ev.id().as_ref() {
                OPEN => show_main(app),
                QUIT => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|t, ev| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                    show_main(t.app_handle());
                }
            });
        if let Some(i) = app.default_window_icon() {
            b = b.icon(i.clone());
        }
        b.build(app).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_values_ask() {
        assert_eq!(OnClose::of("background"), OnClose::Background);
        assert_eq!(OnClose::of("quit"), OnClose::Quit);
        for v in ["", "cancel", "tray"] {
            assert_eq!(OnClose::of(v), OnClose::Ask);
        }
        // 没选过的人升级上来：先问
        assert_eq!(OnClose::of(&captae_core::Settings::default().on_close), OnClose::Ask);
    }

    #[test]
    fn closing_again_while_asked() {
        assert_eq!(again(None), Again::First);
        assert_eq!(again(Some(Duration::from_millis(200))), Again::Ignore);
        assert_eq!(again(Some(Duration::from_secs(3))), Again::Quit);
    }
}
