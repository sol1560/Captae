//! Captae 桌面端（Tauri 2）。
//!
//! 界面是 React 单页应用（apps/desktop/src，`npm run build` 输出到 apps/desktop/dist，打包时嵌进来），这里只做三件事：
//! 1. 启动 captae-core（下载队列、素材库、剪贴板监听）和本地控制接口（给 CLI / MCP / 浏览器插件用）
//! 2. 把 core 的事件转发给页面（`captae://event`）
//! 3. 提供页面调用的命令。不碰窗口、访达、剪贴板的那些，逻辑在核心库的 `captae_core::ops`（HTTP 接口 crates/captae-api 也用它们），
//!    这里和各个 `*_cmds.rs` 里只是 Tauri 命令的封装；哪个入口能调哪条命令见 docs/DESIGN.md 第 16 节

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use captae_core::ffmpeg::TrimOpts;
use captae_core::library::Query;
use captae_core::ops;
use captae_core::presets::Preset;
use captae_core::subtitle::SubOpts;
use captae_core::tr;
use captae_core::{AddRequest, Core, Job, JobAction, Options, Paths, Settings};
use serde_json::{json, Value};
use std::path::PathBuf;
use tauri::{Emitter, Manager, State};

mod agent_cmds;
mod app_update;
mod ask_dir;
mod asset_scope;
mod category_cmds;
mod clip_ask;
mod community;
mod drag_link;
mod edit_cmds;
mod ext_cmds;
mod login;
mod media_server;
mod page_reader;
// 1.0：素材库的播放器（macOS 上是 libmpv + 原生画面层）
mod player;
mod remote_cmds;
#[cfg(target_os = "macos")]
mod menu;
// M3：加入 Apple Music 在本机对歌词时间的组件
#[cfg(target_os = "macos")]
mod music_pack_cmds;
mod open_browser;
mod subs_cmds;
mod task_cmds;
mod theme;
mod tray;
// 搜画面（1.0 第 2 阶段 C 块）
mod vision_cmds;
// 加入 Apple Music（M2）：系统接口（ShazamKit、Apple 事件）和 Tauri 命令，只在 macOS 有
#[cfg(target_os = "macos")]
mod music_cmds;
#[cfg(target_os = "macos")]
mod music_mac;
// M4：开发版测试用的假「音乐」（只在 debug 编译里有）
#[cfg(all(target_os = "macos", debug_assertions))]
mod music_test_host;

type R<T> = Result<T, String>;
fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

mod library_cmds;

struct App {
    core: Core,
}

fn mcp_command() -> String {
    // 装在 PATH 上就写 captae，否则给出安装包里的完整路径
    if captae_core::tools::which("captae").is_some() {
        return "captae".into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| captae_core::native_host::cli_next_to(&p))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "captae".into())
}

#[tauri::command]
fn boot(app: State<App>) -> R<Value> {
    ops::app::boot(&app.core, &mcp_command()).map_err(e)
}

/// 只传改动的字段：`{"concurrency": 4}`。返回合并后的完整设置。
#[tauri::command]
fn set_settings(handle: tauri::AppHandle, app: State<App>, patch: Value) -> R<Settings> {
    let s = app.core.patch_settings(&patch).map_err(e)?;
    // 改了界面语言（patch_settings 里已经换好）：macOS 的菜单栏按新的语言重建
    #[cfg(target_os = "macos")]
    if patch.get("language").is_some() {
        menu::apply(&handle);
    }
    // 托盘菜单也是
    #[cfg(not(target_os = "macos"))]
    if patch.get("language").is_some() {
        tray::relabel(&handle);
    }
    // 改了关窗口时做什么：托盘图标跟着出来或者收掉
    if patch.get("onClose").is_some() {
        tray::sync(&handle);
    }
    // 改了外观：窗口跟着换（页面自己换自己的）
    if patch.get("theme").is_some() {
        theme::apply(&handle, &s);
    }
    Ok(s)
}

#[tauri::command]
async fn deps_status(st: State<'_, App>) -> R<Value> {
    Ok(ops::app::deps_status(&st.core).await)
}

/// 一键安装语音识别（faster-whisper + 模型），作为后台任务跑，进度走 task 事件（kind = setup）。
#[tauri::command]
async fn install_whisper(st: State<'_, App>, model: Option<String>) -> R<Value> {
    ops::app::install_whisper(&st.core, model).await.map_err(e)
}

/// 插件文件夹：安装包里随附在 Resources/extension（macOS、AppImage 拷出来再给用户），开发时用仓库里的 extension/。
/// 仓库的位置是编译时写进程序的绝对路径（里面有编译人的用户名），只在调试版里编译，正式版只认安装包里的（scripts/build-release.sh）
fn extension_dir(app: &tauri::AppHandle, paths: &Paths) -> Option<PathBuf> {
    let bundled = app.path().resource_dir().ok().map(|d| d.join("extension"));
    // macOS、Linux 的 AppImage：安装包里的那份浏览器选不了，用拷出来的（ext_cmds::stable_extension_dir）
    let bundled = bundled.map(|b| if b.join("manifest.json").exists() { ext_cmds::stable_extension_dir(b, paths) } else { b });
    #[cfg(debug_assertions)]
    let dev = Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../extension"));
    #[cfg(not(debug_assertions))]
    let dev: Option<PathBuf> = None;
    [bundled, dev].into_iter().flatten().find(|p| p.join("manifest.json").exists()).map(|p| plain_path(p.canonicalize().unwrap_or(p)))
}

/// Windows 上 canonicalize 会带 `\\?\` 前缀，用户复制去浏览器的选文件夹窗口里粘贴认不出来，去掉。网络路径（`\\?\UNC\`）不动
fn plain_path(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if s.as_bytes().get(1) == Some(&b':') => PathBuf::from(s),
        _ => p,
    }
}

#[tauri::command]
fn extension_path(app: tauri::AppHandle, st: State<App>) -> R<PathBuf> {
    extension_dir(&app, &st.core.paths).ok_or_else(|| tr!("没有找到插件文件夹"))
}

/// 插件还没上架商店：在文件管理器（访达 / 文件资源管理器）里显示插件文件夹，并用对应浏览器打开扩展程序页面，用户照着「加载已解压的扩展程序」装。
/// 认得的浏览器和插件宿主登记的是同一张表（`native_host::browsers`）；`browser` 是表里的 id（chrome / edge-beta / vivaldi / aside……）。
/// 怎么把浏览器起起来按系统分（open_browser.rs）
#[tauri::command]
fn extension_install_help(app: tauri::AppHandle, st: State<App>, browser: Option<String>) -> R<PathBuf> {
    let dir = extension_dir(&app, &st.core.paths).ok_or_else(|| tr!("没有找到插件文件夹"))?;
    let _ = reveal_path(&dir);
    let id = browser.unwrap_or_else(|| "chrome".into());
    let list = captae_core::native_host::browsers(&captae_core::native_host::home_dir());
    // macOS 上表里没有这一家时退回 Chrome（和原来一样）；Windows / Linux 照样按 id 去找
    let b = list.iter().find(|b| b.id == id).or_else(|| if cfg!(target_os = "macos") { list.iter().find(|b| b.id == "chrome") } else { None });
    let id = b.map(|b| b.id).unwrap_or(&id);
    open_browser::open(id, b, extensions_page(id))?;
    Ok(dir)
}

/// 各家浏览器的扩展程序页面。Chromium 系的分支大多也认 chrome://，认不出的一律用它
fn extensions_page(id: &str) -> &'static str {
    match id {
        x if x.starts_with("edge") => "edge://extensions",
        "brave" => "brave://extensions",
        "arc" => "arc://extensions",
        "vivaldi" => "vivaldi://extensions",
        x if x.starts_with("opera") => "opera://extensions",
        _ => "chrome://extensions",
    }
}

/// 来源链接等外部网址用系统浏览器打开（Tauri 里 target=_blank 不会自己开）。
#[tauri::command]
fn open_url(url: String) -> R<()> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(tr!("只能打开网页链接"));
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(e)
}

#[tauri::command]
fn set_presets(app: State<App>, presets: Vec<Preset>) -> R<()> {
    app.core.set_presets(presets).map_err(e)
}

#[tauri::command]
fn preset_check(preset: Preset) -> Vec<bool> {
    ops::app::preset_check(&preset)
}

#[tauri::command]
fn take_sniffed(app: State<App>, url: String) {
    app.core.take_sniffed(&url);
}

#[tauri::command]
fn library_count(app: State<App>) -> R<u64> {
    app.core.lib.count().map_err(e)
}

/// 下载页的「选清晰度和格式」：读这个链接有哪几路、各多大
#[tauri::command]
async fn probe_link(app: State<'_, App>, url: String) -> R<captae_core::probe::ProbeInfo> {
    ops::tasks::probe_link(&app.core, &url).await.map_err(e)
}

#[tauri::command]
fn add_job(app: State<App>, req: AddRequest) -> R<Job> {
    app.core.add(req).map_err(e)
}

#[tauri::command]
fn job_action(app: State<App>, id: u64, action: JobAction) -> R<()> {
    app.core.act(id, action).map_err(e)
}

#[tauri::command]
fn set_variant(app: State<App>, id: u64, idx: usize) -> R<()> {
    app.core.set_variant(id, idx).map_err(e)
}

#[tauri::command]
fn pause_all(app: State<App>) {
    app.core.pause_all();
}

#[tauri::command]
fn resume_all(app: State<App>) {
    app.core.resume_all();
}

#[tauri::command]
fn reveal(path: Option<PathBuf>) -> R<()> {
    let p = path.ok_or_else(|| tr!("文件还没有生成"))?;
    reveal_path(&p)
}

/// 在文件管理器里显示（选中这个文件）。
/// Linux 上 opener 走 D-Bus 的 org.freedesktop.FileManager1（Nautilus、Dolphin、Nemo 都有），没有的话走桌面门户打开文件夹；
/// 两样都没有（精简的桌面、窗口管理器）时再退一步，用默认程序（xdg-open）打开所在的文件夹，不选中
fn reveal_path(p: &std::path::Path) -> R<()> {
    match tauri_plugin_opener::reveal_item_in_dir(p) {
        Ok(()) => Ok(()),
        #[cfg(all(unix, not(target_os = "macos")))]
        Err(err) => {
            tracing::info!("没能在文件管理器里选中 {}（{err}），改成打开所在的文件夹", p.display());
            let dir = if p.is_dir() { p } else { p.parent().unwrap_or(p) };
            tauri_plugin_opener::open_path(dir, None::<&str>).map_err(e)
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        Err(err) => Err(e(err)),
    }
}

/// 用系统的默认程序打开（素材库的「播放」、复刻整站的定格版）。只开素材库里的、保存位置下面的媒体和文稿（`Core::openable`）：
/// 下到的文件叫什么由网站定，不查的话等于网站挑哪个程序来开它（2026-10 安全扫描 F5）
#[tauri::command]
fn open_path(app: State<App>, path: PathBuf) -> R<()> {
    let p = app.core.openable(&path).map_err(e)?;
    tauri_plugin_opener::open_path(p, None::<&str>).map_err(e)
}

#[tauri::command]
fn copy_text(text: String) -> R<()> {
    // 调试版的测试开关 CAPTAE_TEST_NO_CLIPBOARD：不写系统剪贴板，只记一行（不记内容）
    if captae_core::clipboard::writes_disabled() {
        tracing::info!("测试开关 CAPTAE_TEST_NO_CLIPBOARD 开着：没有写系统剪贴板（{} 字）", text.chars().count());
        return Ok(());
    }
    clip::set_text(&text)
}

#[tauri::command]
fn read_clipboard() -> R<String> {
    clip_ask::read_text().ok_or_else(|| tr!("剪贴板里没有文字"))
}

mod clip {
    use clipboard_rs::{Clipboard, ClipboardContext};
    pub fn set_text(t: &str) -> Result<(), String> {
        ClipboardContext::new().and_then(|c| c.set_text(t.to_string())).map_err(|e| e.to_string())
    }
}

#[tauri::command]
async fn choose_save_dir(app: tauri::AppHandle, st: State<'_, App>) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title(tr!("选择保存位置")).pick_folder(move |f| {
        let _ = tx.send(f);
    });
    let Some(dir) = rx.await.map_err(e)? else { return Ok(None) };
    let dir = dir.into_path().map_err(e)?;
    st.core.patch_settings(&json!({"saveDir": dir.display().to_string()})).map_err(e)?;
    Ok(Some(dir.display().to_string()))
}

#[tauri::command]
fn save_dir_label(app: State<App>) -> String {
    ops::app::save_dir_label(&app.core)
}

#[tauri::command]
fn window_ctl(window: tauri::Window, action: String) -> R<()> {
    match action.as_str() {
        "close" => window.close(),
        "min" => window.minimize(),
        "max" => {
            if window.is_maximized().unwrap_or(false) {
                window.unmaximize()
            } else {
                window.maximize()
            }
        }
        _ => Ok(()),
    }
    .map_err(e)
}

/// 素材库一页：`items` 是这一页，`total` 是符合筛选的总数，`all` 是库里一共多少，
/// `sites` / `tags` 给筛选条用。翻页用 q.limit / q.offset。
/// 在后台线程上查：「只看文件不在了的」要把符合条件的文件都看一遍，放在主线程上窗口会卡住。
#[tauri::command]
async fn library_query(handle: tauri::AppHandle, app: State<'_, App>, q: Query) -> R<Value> {
    let core = app.core.clone();
    let page = tokio::task::spawn_blocking(move || ops::library::query(&core, &q)).await.map_err(e)?.map_err(e)?;
    // 这一页素材所在的文件夹（网格里图片素材直接用原文件、预览播放用原文件）
    asset_scope::allow_assets(&handle, &page.items);
    Ok(json!(page))
}

#[tauri::command]
fn library_tags(app: State<App>, id: i64, add: Option<String>, remove: Option<String>) -> R<Vec<String>> {
    ops::library::tags(&app.core, id, add, remove).map_err(e)
}

#[tauri::command]
async fn task_convert(st: State<'_, App>, id: i64, format: String, height: Option<u32>, quality: Option<String>) -> R<Value> {
    ops::tasks::convert(&st.core, id, format, height, quality).await.map_err(e)
}

#[tauri::command]
async fn task_subtitle(st: State<'_, App>, id: i64, opts: SubOpts, burn: bool, embed: Option<String>, style: Option<String>) -> R<Value> {
    // embed：track（字幕轨）/ burn（烧进画面）/ none；旧的调用只给 burn（2026-12-17）
    let how = captae_core::subtitle::Embed::from_args(burn, embed.as_deref());
    ops::tasks::subtitle(&st.core, id, opts, how, captae_core::subtitle::SubStyle::parse(style.as_deref())).await.map_err(e)
}

#[tauri::command]
async fn task_trim(st: State<'_, App>, id: i64, opts: TrimOpts) -> R<Value> {
    ops::tasks::trim(&st.core, id, opts).await.map_err(e)
}

fn show_main(app: &tauri::AppHandle) {
    // 开发调试：测试版不把窗口拿到前面（插件实测时点「在 Captae 里查看」「打开 Captae」会让测试版弹到屏幕最上面、抢走焦点，
    // 用户在用电脑时会被打扰、甚至当成自己的 Captae 来用）。页面照样跳到要去的地方，用调试入口读页面核对。正式版不包含
    #[cfg(debug_assertions)]
    if std::env::var_os("CAPTAE_TEST_NO_SHOW").is_some() {
        tracing::info!("测试开关 CAPTAE_TEST_NO_SHOW 开着：没有把窗口拿到前面");
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    // 窗口出来了：没选留在后台的话托盘图标收掉
    tray::moved(app, false);
}

fn fit_to_screen(w: &tauri::WebviewWindow) {
    let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) else { return };
    let scale = m.scale_factor();
    let area = m.work_area();
    let (aw, ah) = (area.size.width as f64 / scale, area.size.height as f64 / scale);
    let Ok(size) = w.outer_size() else { return };
    let (ww, wh) = (size.width as f64 / scale, size.height as f64 / scale);
    if ww <= aw && wh <= ah {
        return;
    }
    let nw = ww.min(aw * 0.94).max(360.0);
    let nh = wh.min(ah * 0.94).max(560.0);
    let _ = w.set_size(tauri::LogicalSize::new(nw, nh));
    let _ = w.center();
}

/// 插件、命令行要求打开窗口时带的目的地（core 的 `FocusTarget::href`，比如 /library?asset=5），
/// 交给页面自己跳（`window.captaeGo`，见 src/lib/route.ts），不重新加载页面。
fn go_to(app: &tauri::AppHandle, href: &str) {
    let Some(w) = app.get_webview_window("main") else { return };
    let js = format!("window.captaeGo && window.captaeGo({})", serde_json::to_string(&route_of(href)).unwrap_or_default());
    let _ = w.eval(&js);
}

/// 路由照原样用；旧界面的地址也认（app-library.html#asset=5 → /library?asset=5，app-downloads.html#paste → /downloads?paste，
/// app-agent.html → /agent），以免哪里还有旧写法。认不出的页面一律去下载页。
fn route_of(href: &str) -> String {
    let (path, hash) = match href.split_once('#') {
        Some(x) => x,
        None => href.split_once('?').unwrap_or((href, "")),
    };
    let page = path.trim_start_matches('/').trim_start_matches("app-").trim_end_matches(".html");
    let page = if matches!(page, "downloads" | "library" | "subs" | "agent" | "extension") { page } else { "downloads" };
    if hash.is_empty() {
        format!("/{page}")
    } else {
        format!("/{page}?{hash}")
    }
}

/// 写进 `<数据目录>/app_path`，插件宿主在桌面端没开时用它把桌面端拉起来
fn app_path() -> Option<PathBuf> {
    // Linux 的 AppImage：程序实际跑在每次启动都换地方的临时挂载点里（/tmp/.mount_XXXX/usr/bin/…），
    // 要写的是 .AppImage 文件本身（AppImage 的运行时把它放在环境变量 APPIMAGE 里）
    #[cfg(target_os = "linux")]
    if let Some(p) = std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let exe = std::env::current_exe().ok()?;
    // macOS：写 .app 包路径，给 `open -a` 用
    if cfg!(target_os = "macos") {
        if let Some(app) = exe.ancestors().find(|p| p.extension().map(|e| e == "app").unwrap_or(false)) {
            return Some(app.to_path_buf());
        }
    }
    // Windows：安装目录里的 captae-desktop.exe；Linux 的 deb：/usr/bin/captae-desktop（current_exe 已经解开了符号链接）
    Some(exe)
}

/// 页面脚本出错时写进日志，方便排查用户反馈。
#[tauri::command]
fn js_log(level: String, msg: String) {
    ops::app::js_log(&level, &msg);
}

// ------------------------------------------------------------------ 下载可靠性（第一阶段）新加的命令

/// 下载引擎（yt-dlp）的状态：版本、来源（custom / managed / bundled / system）、自动更新的记录、JS 运行时。
#[tauri::command]
async fn engine_status(st: State<'_, App>) -> R<Value> {
    Ok(ops::app::engine_status(&st.core).await)
}

/// 设置里 Captae Engine 卡的数据：各组成部分的版本、来源、许可证，yt-dlp 的更新情况。
#[tauri::command]
async fn engine_parts(st: State<'_, App>) -> R<captae_core::updater::EngineParts> {
    Ok(ops::app::engine_parts(&st.core).await)
}

/// 「看许可证全文」：打开安装包里放许可证的那个文件夹。路径是 Captae 自己找的，不收页面传来的。
#[tauri::command]
fn open_licenses(st: State<'_, App>) -> R<()> {
    let dir = st.core.toolbox().licenses_dir().ok_or_else(|| tr!("没有找到许可证文件，重新安装 Captae 可以修好"))?;
    tauri_plugin_opener::open_path(dir, None::<&str>).map_err(e)
}

/// 「检查更新」：查 GitHub 上 yt-dlp 的最新版，有就下载、验签、自检后换上。`force` 为真时同一版本也重装一遍。
#[tauri::command]
async fn engine_update(st: State<'_, App>, force: Option<bool>) -> R<captae_core::updater::Report> {
    Ok(ops::app::engine_update(&st.core, force.unwrap_or(false)).await)
}

/// 现在走的代理：{mode, http, https, noProxy, pac, system, aria2}。
#[tauri::command]
async fn proxy_status(st: State<'_, App>) -> R<Value> {
    Ok(ops::app::proxy_status(&st.core))
}

/// 播放列表 / 多视频帖子选好了条目：每个条目单独成一个下载任务，原来等选择的那个任务去掉。
/// `ids` 是 `entries[].id`（也认序号 `n`），`["all"]` 表示全部。返回新建的任务。
#[tauri::command]
fn choose_entries(app: State<App>, id: u64, ids: Vec<String>) -> R<Vec<Job>> {
    app.core.choose(id, &ids).map_err(e)
}

/// 数据目录：设了 CAPTAE_HOME（测试版）就用它下面的，否则用正式的
fn data_paths() -> anyhow::Result<Paths> {
    match std::env::var_os("CAPTAE_HOME") {
        Some(h) => Ok(Paths::portable(&PathBuf::from(h))),
        None => Paths::default_for_user(),
    }
}

fn main() {
    // Linux：Chrome 给它启动的程序（插件宿主，宿主再拉起 Captae）设 DBUS_SESSION_BUS_ADDRESS=disabled:，
    // 单实例插件连会话总线时认不得这个写法，一启动就 panic（2026-11-25 Devin 上插件拉起 AppImage 实测）。
    // 去掉它，按默认位置（$XDG_RUNTIME_DIR/bus）找会话总线。要在起任何线程之前做
    #[cfg(target_os = "linux")]
    if std::env::var("DBUS_SESSION_BUS_ADDRESS").is_ok_and(|v| v.trim().is_empty() || v.starts_with("disabled")) {
        std::env::remove_var("DBUS_SESSION_BUS_ADDRESS");
    }
    // 日志写 stderr（和命令行一样）：插件宿主拉起桌面端时把 stderr 接到 launch.log，Windows 的图形程序 stdout 常常没有地方去
    tracing_subscriber::fmt().with_writer(std::io::stderr).with_env_filter(tracing_subscriber::EnvFilter::from_env("CAPTAE_LOG")).init();
    let args: Vec<String> = std::env::args().collect();
    let background = args.iter().any(|a| a == "--background");
    // --page library|agent：直接打开某一页（托盘菜单、系统通知点进来用）
    let start_page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).cloned();
    // 界面语言：macOS 的菜单栏在 setup 之前就建好装上（menu.rs），先按设置定下来（Core::open 里会按同一份设置再定一次）
    // 外观也在这时读：主窗口在 setup 之前就建好了（theme.rs）
    let settings = data_paths().map(|p| Settings::load(&p.settings())).unwrap_or_default();
    captae_core::i18n::apply(&settings.language);
    let mut context = tauri::generate_context!();
    theme::before_build(&mut context, &settings);
    // 播放器的调试开关（只在调试版里有内容，见 player::before_launch）
    player::before_launch();
    let builder = tauri::Builder::default();
    // macOS：菜单栏换成自己建的、跟着界面语言走的（Tauri 默认的那份是写死的英文）；其他平台没有菜单栏，保持现状
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu::initial);
    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // 主窗口不跳去别的网站：Linux 上从网页拖进来的链接会让它直接打开那个网页，拦下来当成拖进来的链接下载（drag_link.rs）
        .plugin(drag_link::nav_guard())
        // Captae 自己的更新（app_update.rs）：只在 Rust 里用，页面不直接调插件（没给 updater:* 权限）
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let paths = data_paths()?;
            let sidecar = std::env::current_exe().ok().and_then(|p| captae_core::tools::sidecar_dir_of(&p));
            let core = tauri::async_runtime::block_on(Core::open(Options { paths: paths.clone(), sidecar_dir: sidecar, restore: true }))?;
            let _ = core.lib.interrupt_running_calls();
            // 页面能用 asset 协议读的地方：缩略图和保存位置，素材所在的文件夹用到时再放行（asset_scope.rs）
            asset_scope::init(app.handle(), &core);
            // Linux：素材库播放走本机小服务（WebKitGTK 放不了 asset 协议的视频，见 media_server.rs）
            #[cfg(target_os = "linux")]
            media_server::MediaServer::start(app.handle());
            // 登录窗口的存储交给核心库（下载时按网站读 cookies），越早越好：恢复的任务马上就会开始
            app.manage(login::Login::default());
            login::prepare(app.handle());
            core.set_login_store(std::sync::Arc::new(login::DesktopStore(app.handle().clone())));
            // 在浏览器里登录：插件经宿主、本机接口把浏览器里登录好的 cookies 交回来（login.rs 的 DesktopHandoff）
            captae_core::login::set_handoff(std::sync::Arc::new(login::DesktopHandoff(app.handle().clone())));
            // 看不见的网页（抖音这种下载引擎读不了、网页自己拿得到的网站，见 page_reader.rs）
            captae_core::webpage::set_reader(std::sync::Arc::new(page_reader::Reader::new(app.handle().clone())));
            // 加入 Apple Music（M2）：ShazamKit 认歌、给「音乐」发 Apple 事件都要在 Captae 自己的进程里做（music_mac.rs）
            #[cfg(target_os = "macos")]
            captae_core::music::host::set_host(std::sync::Arc::new(music_mac::Host));
            // M4：开发版设了 CAPTAE_TEST_MUSIC_HOST 时换成假的「音乐」（music_test_host.rs），后登记的算数，不碰这台 Mac 真的「音乐」
            #[cfg(all(target_os = "macos", debug_assertions))]
            music_test_host::install();
            // 再跑一次「用 AI 复刻」时已有的工程移进废纸篓（核心库没有 trash，见 web.rs 的 set_trasher）
            captae_core::web::set_trasher(std::sync::Arc::new(|p: &std::path::Path| library_cmds::move_to_trash(p).map_err(library_cmds::trash_error)));
            if !login::separate_store() {
                tracing::info!("macOS 14 以下没有单独的网页数据存储：登录窗口用默认存储（和 Captae 界面共用）");
            }
            // 拷出来给浏览器用的插件文件夹（AppImage、macOS）：换了新版先更新它，再开下面的控制接口。
            // 插件从接口听说 Captae 更新了就从这里重新加载自己，同一版只试一次，晚了会读到旧的
            if ext_cmds::refresh_on_start(&paths) {
                let _ = extension_dir(app.handle(), &paths);
            }
            // 本地控制接口：CLI、MCP、浏览器插件通过它找到这个窗口
            let h = app.handle().clone();
            let on_focus: captae_core::api::OnFocus = std::sync::Arc::new(move |t: captae_core::api::FocusTarget| {
                let h2 = h.clone();
                let _ = h.run_on_main_thread(move || {
                    // 插件「在访达中显示」下好的字幕：只在文件管理器里选中，不把 Captae 拿到前面
                    if let Some(p) = &t.reveal {
                        if let Err(err) = reveal_path(p) {
                            tracing::info!("没能在文件管理器里显示 {}：{err}", p.display());
                        }
                        return;
                    }
                    show_main(&h2);
                    if let Some(href) = t.href() {
                        go_to(&h2, &href);
                    }
                });
            });
            // 「每次下载都问我存到哪」：要在接口开之前接上，插件把 Captae 拉起来以后马上就会交来下载
            ask_dir::start(app.handle(), &core);
            tauri::async_runtime::block_on(captae_core::api::serve(core.clone(), on_focus))?;
            // 让手机连接这台电脑（局域网，和上面的本机控制接口分开）：上次开着就接着开；手机 App 发布以前不开（remote_cmds.rs 的 PHONES_ENABLED）
            remote_cmds::init(app.handle(), &core);
            if let Some(p) = app_path() {
                let _ = std::fs::write(paths.data.join("app_path"), p.display().to_string());
            }
            // 浏览器插件的宿主：没注册或指向别的 captae 就重新注册。
            // 用 CAPTAE_HOME 跑的测试版不注册（不然会把浏览器里的插件指到测试版上），要测插件时设 CAPTAE_REGISTER_HOST=1
            if std::env::var_os("CAPTAE_HOME").is_none() || std::env::var_os("CAPTAE_REGISTER_HOST").is_some() {
                ext_cmds::register_native_host(&paths.data);
            }
            // 剪贴板提示：复制了视频链接、1 分钟内把 Captae 拿到前面才问（clip_ask.rs）
            clip_ask::start(app.handle().clone(), &paths.data);
            // 主窗口的背景色：跟随系统时要等窗口建好才知道现在是浅色还是深色（theme.rs）
            theme::paint(app.handle(), None);
            // 预热外部工具：macOS 第一次运行一个陌生程序要做安全检查（yt-dlp 要 10 秒左右），
            // 启动时在后台先各跑一次，用户第一次下载就不用等
            {
                let c = core.clone();
                tauri::async_runtime::spawn(async move {
                    let t = std::time::Instant::now();
                    let _ = c.toolbox().status().await;
                    tracing::info!("外部工具预热用了 {:.1}s", t.elapsed().as_secs_f64());
                });
            }
            // 后台的三件事（核心库 ops::background，间隔写在那里）：启动 20 秒后补上还没归类的素材、30 秒后给旧素材回填逐句字幕（搜台词用）、
            // 订阅先对一遍账，60 秒后查到期的，之后每 10 分钟一次。里面要起 tokio 任务，setup 跑在主线程上、不在运行时里，所以包一层 block_on
            let _ = tauri::async_runtime::block_on(async { ops::background::start(core.clone()) });
            // core 事件 → 页面
            let mut rx = core.subscribe();
            let h = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(ev) => {
                            // 新下载好的文件、换了的保存位置：先放行，页面收到事件去读的时候就能显示
                            asset_scope::on_event(&h, &ev);
                            let _ = h.emit("captae://event", &ev);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            app.manage(App { core });
            // 播放器（player/）：mpv 到第一次打开素材时才加载；这里只登记状态，macOS 上顺带核对主窗口的 webview 不画背景
            app.manage(player::Player::new(app.handle()));
            player::init(app.handle());
            // Captae 自己的更新：读记录、算装不装得了，打开 1 分钟后查一次，之后每 24 小时一次（app_update.rs）
            app_update::init(app.handle(), &paths.data);
            // 被 kill（SIGTERM）、终端关掉（SIGHUP）、终端里按 Ctrl-C（SIGINT）时也和 ⌘Q 一样收拾再退出
            quit_on_signals(app.handle().clone());
            // --page library：页面还没加载，直接把地址换成 index.html#/library（单页应用按 # 选页面）
            if let (Some(p), Some(w)) = (start_page.as_deref(), app.get_webview_window("main")) {
                if matches!(p, "downloads" | "library" | "subs" | "agent" | "extension") {
                    if let Ok(mut u) = w.url() {
                        u.set_path("/index.html");
                        u.set_fragment(Some(&format!("/{p}")));
                        let _ = w.navigate(u);
                    }
                }
            }
            // 开发调试：登录窗口的测试钩子（<数据目录>/login-test.json，见 login.rs，正式版不包含）
            #[cfg(debug_assertions)]
            login::debug_hooks(app.handle().clone(), paths.data.clone());
            // 开发调试：台前调度开着时，没抢到前台的测试版主窗口会被收进侧边条（报出来的大小是缩略图那么小）、WebKit 也不画。
            // 实测时设 CAPTAE_TEST_ONTOP 让主窗口浮在最上面、照常画（和登录窗口一样；正式版不包含）
            #[cfg(all(debug_assertions, target_os = "macos"))]
            if std::env::var_os("CAPTAE_TEST_ONTOP").is_some() {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_always_on_top(true);
                    let _ = w.with_webview(login::keep_painting_pv);
                }
            }
            // 开发调试：把 JS 写进 <数据目录>/eval.js，主窗口会执行它（用于自动化走查界面，正式版不包含）
            #[cfg(debug_assertions)]
            {
                let h = app.handle().clone();
                let f = paths.data.join("eval.js");
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                        if let Ok(js) = std::fs::read_to_string(&f) {
                            let _ = std::fs::remove_file(&f);
                            if let Some(w) = h.get_webview_window("main") {
                                let _ = w.eval(&js);
                            }
                        }
                    }
                });
            }
            // 默认 1440×900 比小屏幕（13 寸笔记本）的可用区域大时，按屏幕缩小并居中，
            // 否则系统会把窗口压小而网页层不跟着变，内容整体下移、底部被截掉。
            if let Some(w) = app.get_webview_window("main") {
                fit_to_screen(&w);
            }
            if background {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            // Windows / Linux 的主窗口一开始就是无边框的（tauri.windows.conf.json、tauri.linux.conf.json），窗口按钮由界面画（shell/WindowControls.tsx）；
            // 不在这里运行时再去边框，免得先画出系统标题栏再消失、闪一下。
            // 这两个配置里主窗口一开始是藏着的：按屏幕缩好大小以后再显示，带 --background 启动（插件宿主拉起来的）就一直不显示，不会先闪一下再藏起来
            #[cfg(not(target_os = "macos"))]
            if !background {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                }
            }
            // 选了关窗口时留在后台、或者这次一开始就藏着：托盘图标放上（tray.rs）
            tray::moved(app.handle(), background);
            // 刚更新完的第一次打开：把主窗口拿到前面。macOS 上 Tauri 的 restart 经 LaunchServices 用 `open -n -g` 打开（-g：不到前台），
            // 旧窗口一关、新窗口出来却在别的窗口后面；Windows 是安装程序把它打开的，也不一定在前面。带 --background 启动的不动
            if !background && app.try_state::<app_update::AppUpdate>().is_some_and(|u| u.just_updated()) {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|w, ev| {
            // 剪贴板提示要知道 Captae 在不在前台、主窗口什么时候被拿到前面（登录窗口里复制的也算在 Captae 里复制的）。
            // Windows 上焦点在 WebView2 的子窗口里，这个事件不可靠，由 clip_ask 自己看前台窗口
            #[cfg(not(windows))]
            if let tauri::WindowEvent::Focused(f) = ev {
                clip_ask::focus_changed(w.app_handle(), w.label(), *f);
            }
            // 跟随系统时系统换了外观：主窗口的背景色跟着换（theme.rs）。macOS 上不听这个，只听页面的（`theme_shown`）
            #[cfg(not(target_os = "macos"))]
            if let (tauri::WindowEvent::ThemeChanged(t), "main") = (ev, w.label()) {
                theme::system_changed(w.app_handle(), *t);
            }
            if w.label() == login::WINDOW {
                login::on_window_event(w, ev);
                return;
            }
            // 点了关闭：按设置问一句、留在后台或者退出（tray.rs）
            if let (tauri::WindowEvent::CloseRequested { api, .. }, "main") = (ev, w.label()) {
                tray::close_requested(w.app_handle(), api);
            }
            // 主窗口真的关了（没被上面拦下）才算退出：删掉 control.json（命令行、MCP、插件靠它找桌面端），登录窗口也一起关
            if let (tauri::WindowEvent::Destroyed, "main") = (ev, w.label()) {
                if let Some(a) = w.app_handle().try_state::<App>() {
                    captae_core::api::clear(&a.core);
                }
                login::close_all(w.app_handle());
                page_reader::close(w.app_handle());
                remote_cmds::shutdown(w.app_handle());
                // 退出时还在下载、转换：把 yt-dlp、ffmpeg、aria2c 连同它们的子进程结束，不留在后台继续跑
                captae_core::tools::kill_all();
            }
        })
        .invoke_handler(invoke_handler())
        .build(context)
        .expect("Captae 启动失败")
        .run(|app, ev| {
            // 点了程序坞里的图标：主窗口藏着的话拿出来（关窗口时留在后台，或者带 --background 启动的）
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = ev {
                if app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true)) {
                    show_main(app);
                }
            }
            // ⌘Q（菜单里的「退出」）走的是 NSApp terminate：主窗口来不及收到 Destroyed，进程就结束了。
            // 这里同样删掉 control.json，把还在跑的 yt-dlp、ffmpeg、aria2c、Python 连同子进程结束。
            // 收到 SIGTERM、SIGHUP、SIGINT（Windows 是控制台的 Ctrl-C、Ctrl-Break、关掉控制台）时也走这里（quit_on_signals 调 AppHandle::exit）。
            // Windows 关机、注销：系统发 WM_ENDSESSION，tao 收到后结束事件循环，Tauri 发 RunEvent::Exit，也走这里，
            // 在这个回调返回之前做完（返回以后系统才结束进程），见 docs/DESIGN.md 第 11 节「退出」
            // 录直播的原始数据是边写边能读的格式，留在原处，下次打开时整理好（queue.rs 的 recover_recording）
            if let tauri::RunEvent::Exit = ev {
                // 播放器先收：摘掉原生画面层、让 mpv 退出再销毁（顺序见 player/mac.rs）
                player::shutdown(app);
                cleanup_on_exit(app);
                // 有下好的新版：正常退出时装上，下次打开就是新版（收到结束信号、关机时不装，见 app_update::on_exit）
                app_update::on_exit(app, QUITTING.load(std::sync::atomic::Ordering::SeqCst));
            }
        });
}

/// 退出时要做的收拾：删 control.json（命令行、MCP、插件靠它找桌面端）、关掉给手机的服务、结束还在跑的 yt-dlp、ffmpeg、aria2c 连同子进程。
/// Windows 上装更新时插件会直接结束进程，运行安装程序之前也调它（app_update.rs 的 on_before_exit）
fn cleanup_on_exit(app: &tauri::AppHandle) {
    if let Some(a) = app.try_state::<App>() {
        captae_core::api::clear(&a.core);
    }
    remote_cmds::shutdown(app);
    captae_core::tools::kill_all();
}

/// 已经开始退出了（收到过一个结束信号）
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 收到 SIGTERM（`kill`、系统关机时结束进程）、SIGHUP（启动它的终端关掉了）、SIGINT（终端里按 Ctrl-C）：
/// 走 `AppHandle::exit(0)`，触发 `RunEvent::Exit`，和 ⌘Q 一样删掉 control.json、结束还在跑的 yt-dlp、ffmpeg、aria2c 连同子进程。
/// 不接住的话进程直接没了，退出流程一步都不走，它们留成孤儿接着下载、接着录。录直播的原始数据留在原处，下次打开时整理好（recover_recording）。
/// 兜底：正常退出 5 秒还没走完（界面卡住了），或者又收到一个信号，就自己收拾完直接退出。Linux 上也是这一份（注销、关机时 systemd 先发 SIGTERM）
#[cfg(unix)]
fn quit_on_signals(app: tauri::AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    for (kind, name) in [(SignalKind::terminate(), "SIGTERM"), (SignalKind::hangup(), "SIGHUP"), (SignalKind::interrupt(), "SIGINT")] {
        let app = app.clone();
        // signal() 要挂到 tokio 运行时上，得在运行时里调：setup 跑在主线程上，不在运行时里（直接调会 panic）
        tauri::async_runtime::spawn(async move {
            let mut s = match signal(kind) {
                Ok(s) => s,
                Err(err) => {
                    tracing::warn!("接不住 {name}：{err}");
                    return;
                }
            };
            while s.recv().await.is_some() {
                quit_on(&app, name);
            }
        });
    }
}

/// Windows：正式版是窗口程序、没有控制台，关机和注销走 WM_ENDSESSION（见 main 里 `RunEvent::Exit` 的注释），这里不用管。
/// 调试版、或者从命令行带控制台跑的时候，接住控制台的 Ctrl-C、Ctrl-Break、关掉控制台窗口，和 unix 收到信号一样收拾完再退出
#[cfg(windows)]
fn quit_on_signals(app: tauri::AppHandle) {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};
    macro_rules! on {
        ($make:expr, $name:literal) => {{
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let mut s = match $make {
                    Ok(s) => s,
                    Err(err) => {
                        tracing::warn!("接不住 {}：{err}", $name);
                        return;
                    }
                };
                while s.recv().await.is_some() {
                    quit_on(&app, $name);
                }
            });
        }};
    }
    on!(ctrl_c(), "Ctrl-C");
    on!(ctrl_break(), "Ctrl-Break");
    on!(ctrl_close(), "关掉控制台");
}

#[cfg(not(any(unix, windows)))]
fn quit_on_signals(_app: tauri::AppHandle) {}

/// 收到一个结束信号：第一次走正常的退出流程，5 秒没走完就直接收拾完退出；又来一个就不等了
#[cfg(any(unix, windows))]
fn quit_on(app: &tauri::AppHandle, name: &str) {
    use std::sync::atomic::Ordering;
    if QUITTING.swap(true, Ordering::SeqCst) {
        tracing::info!("又收到 {name}：不等了，直接收拾完退出");
        force_quit(app);
    }
    tracing::info!("收到 {name}：和 ⌘Q 一样收拾完再退出");
    app.exit(0);
    let a2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(5));
        tracing::warn!("正常退出 5 秒还没走完：直接收拾完退出");
        force_quit(&a2);
    });
}

/// 不走 Tauri 的退出流程，自己做 `RunEvent::Exit` 里那两件事再退出
#[cfg(any(unix, windows))]
fn force_quit(app: &tauri::AppHandle) -> ! {
    if let Some(a) = app.try_state::<App>() {
        captae_core::api::clear(&a.core);
    }
    captae_core::tools::kill_all();
    std::process::exit(0);
}

/// 页面能调的命令。登录窗口里的 webview 先过一层白名单（login::allowed）：网站那块什么都不能调，
/// 工具条只能调它自己那几个。（Tauri 对远程来源本来就要过权限检查，这是第二道。）
fn invoke_handler() -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    // 让编译器知道 generate_handler! 生成的闭包收的是什么
    fn typed<F: Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static>(f: F) -> F {
        f
    }
    let handler = typed(tauri::generate_handler![
            boot, set_settings, theme::theme_shown, set_presets, preset_check, take_sniffed, library_count, probe_link, add_job, job_action, set_variant, pause_all, resume_all,
            reveal, open_path, copy_text, read_clipboard, clip_ask::clip_check, media_server::media_src, choose_save_dir, ask_dir::choose_job_dir, save_dir_label, window_ctl, tray::close_choice, library_query, library_tags,
            task_convert, task_subtitle, task_trim, js_log, deps_status, open_url, install_whisper, extension_path, extension_install_help,
            subs_cmds::subs_list, subs_cmds::sub_add, subs_cmds::sub_update, subs_cmds::sub_remove, subs_cmds::sub_check, subs_cmds::sub_item,
            library_cmds::library_get, library_cmds::library_find_url, library_cmds::library_import, library_cmds::copy_files, drag_link::drag_link, library_cmds::library_cues_search, library_cmds::library_cues, library_cmds::task_cut_lines, library_cmds::library_remove, library_cmds::library_remove_missing, library_cmds::library_trash, library_cmds::library_trash_many, library_cmds::library_share,
            library_cmds::library_frames, library_cmds::library_waveform, library_cmds::subtitle_tracks, library_cmds::pick_audio_file,
            library_cmds::task_concat, library_cmds::site_open, library_cmds::site_project_dir, library_cmds::site_open_project, library_cmds::site_snapshot,
            category_cmds::library_categories, category_cmds::category_save, category_cmds::category_delete, category_cmds::category_merge,
            category_cmds::category_reorder, category_cmds::asset_set_category, category_cmds::categorize_estimate, category_cmds::categorize_propose,
            category_cmds::categorize_apply, category_cmds::categorize_discard, category_cmds::categorize_rest, category_cmds::ai_tags_clear, category_cmds::llm_test,
            agent_cmds::mcp_status, agent_cmds::agent_info, agent_cmds::mcp_config_plan, agent_cmds::mcp_config_write,
            agent_cmds::pick_folder, agent_cmds::export_skill, agent_cmds::preset_trial,
            ext_cmds::extension_status, ext_cmds::extension_register, ext_cmds::extension_test,
            engine_status, engine_parts, open_licenses, engine_update, proxy_status, choose_entries,
            login::login_open, login::login_close, login::login_sites, login::login_logout, login::login_import_cookies,
            login::login_bar_state, login::login_done, login::login_cancel, login::login_browser, login::login_show_extension,
            task_cmds::task_cancel,
            edit_cmds::edl_get, edit_cmds::edl_set, edit_cmds::task_export_edl, edit_cmds::library_keyframes, edit_cmds::library_frames_at,
            remote_cmds::remote_status, remote_cmds::remote_enable, remote_cmds::remote_pairing, remote_cmds::remote_revoke,
            app_update::app_update_status, app_update::app_update_check, app_update::app_update_download, app_update::app_update_restart, community::community,
            // 搜画面（1.0 第 2 阶段 C 块）
            vision_cmds::library_frames_search, vision_cmds::frame_index_status, vision_cmds::frame_index_set,
            // 1.0 第 2 阶段 A 块：播放器
            player::player_open, player::player_close, player::player_cmd, player::player_rect, player::player_shot,
            // ---- 加入 Apple Music（M2）：只在 macOS 注册
            #[cfg(target_os = "macos")] music_cmds::music_prepare,
            #[cfg(target_os = "macos")] music_cmds::task_music_add,
            #[cfg(target_os = "macos")] music_cmds::music_reveal,
            #[cfg(target_os = "macos")] music_cmds::music_permission,
            #[cfg(target_os = "macos")] music_cmds::music_open_privacy,
            #[cfg(target_os = "macos")] music_cmds::pick_image_file,
            // ---- M2 到这里
            // M3：加入 Apple Music 在本机对歌词时间的组件（只在 macOS 编）
            #[cfg(target_os = "macos")]
            music_pack_cmds::music_pack_install,
            #[cfg(target_os = "macos")]
            music_pack_cmds::music_pack_remove
        ]);
    move |invoke| {
        let (label, cmd) = (invoke.message.webview_ref().label().to_string(), invoke.message.command().to_string());
        if !login::allowed(&label, &cmd) {
            tracing::warn!("拒绝了 {label} 调用 {cmd}");
            invoke.resolver.reject(tr!("{cmd} 不允许在这里调用", cmd = cmd));
            return true;
        }
        handler(invoke)
    }
}

#[cfg(test)]
mod tests {
    use super::{plain_path, route_of};

    #[test]
    fn verbatim_prefix_is_dropped() {
        assert_eq!(plain_path(r"\\?\C:\Users\a\Captae\extension".into()), std::path::PathBuf::from(r"C:\Users\a\Captae\extension"));
        for same in [r"\\?\UNC\nas\x", r"C:\x", "/Applications/Captae.app"] {
            assert_eq!(plain_path(same.into()), std::path::PathBuf::from(same));
        }
    }

    #[test]
    fn routes() {
        // core 现在给的路由
        assert_eq!(route_of("/library?asset=5"), "/library?asset=5");
        assert_eq!(route_of("/downloads?paste"), "/downloads?paste");
        assert_eq!(route_of("/extension"), "/extension");
        // 插件「在 Captae 里查看」某个任务（core FocusTarget::job）：下载页认 ?t=
        let job = captae_core::api::FocusTarget { page: Some("downloads".into()), job: Some(12), ..Default::default() };
        assert_eq!(route_of(&job.href().unwrap()), "/downloads?t=12");
        assert_eq!(route_of("/downloads?t=12"), "/downloads?t=12");
        // 旧界面的写法也认
        assert_eq!(route_of("app-library.html#asset=5"), "/library?asset=5");
        assert_eq!(route_of("app-downloads.html#paste"), "/downloads?paste");
        assert_eq!(route_of("app-downloads.html#t=12"), "/downloads?t=12");
        assert_eq!(route_of("app-agent.html"), "/agent");
        // 认不出的去下载页
        assert_eq!(route_of("nowhere.html"), "/downloads");
    }
}
