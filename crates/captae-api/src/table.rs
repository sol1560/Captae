//! 入口权限表：每条命令哪几个入口能调。表里没有的命令一律拒绝（403）。

/// 请求是从哪个入口进来的。这一层不管认证：调用方（桌面端、`captae-remote`、以后的 `captae-server`）先认好人，再告诉这一层是哪个入口
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entry {
    /// 桌面端自己的界面（进程内，照旧走 Tauri 的 invoke；这个入口给进程内直接调 [`crate::Api::call`] 用）
    Desktop,
    /// 局域网里配对过的手机、平板
    Lan,
    /// 公网上登录过的主人：网页版、不在家时的手机
    Web,
}

impl Entry {
    /// 日志里的名字
    pub fn name(self) -> &'static str {
        match self {
            Entry::Desktop => "desktop",
            Entry::Lan => "lan",
            Entry::Web => "web",
        }
    }
}

/// 表里的一条命令
#[derive(Debug, Clone, Copy)]
pub struct Cmd {
    /// 命令名，和 Tauri 命令同名
    pub name: &'static str,
    /// 哪几个入口能调
    pub entries: &'static [Entry],
}

use Entry::{Desktop, Lan, Web};

/// 主人才能做的：桌面端的界面、网页版登录过的主人。手机不能（改设置、删素材、整理分类、订阅、处理素材……）
const OWNER: &[Entry] = &[Desktop, Web];
/// 手机也能做的：`captae-remote` 现在的白名单（加任务、对任务做动作、选清晰度、选条目、查素材库、看一条素材），
/// 加上只读的分类、逐句字幕、搜台词，和简单剪辑里回去的东西不带路径的那 4 条（读写剪辑方案、关键帧、波形；1.0 第 4 阶段）。
/// 手机拿到的任务和素材里没有电脑上的路径（`captae_core::ops::lan`）
const ANYONE: &[Entry] = &[Desktop, Lan, Web];

const fn owner(name: &'static str) -> Cmd {
    Cmd { name, entries: OWNER }
}
const fn anyone(name: &'static str) -> Cmd {
    Cmd { name, entries: ANYONE }
}

/// 进接口的 70 条命令（S3 验证时归的类：原型里实现过的 26 条，加上「搬过去就能用」的 33 条；1.0 新加的 `engine_parts` 1 条、简单剪辑 5 条、搜画面 3 条；批量清掉失效素材 1 条；选清晰度和格式的 `probe_link` 1 条）。
/// 加一条命令：在这里登记它和能调它的入口，在 `cmds.rs` 的 `run` 里接上；不登记的调不到
pub const COMMANDS: &[Cmd] = &[
    // ---- 启动、设置、状态
    owner("boot"),
    owner("js_log"),
    owner("set_settings"),
    owner("save_dir_label"),
    owner("deps_status"),
    owner("install_whisper"),
    owner("engine_status"),
    owner("engine_parts"),
    owner("engine_update"),
    owner("proxy_status"),
    // ---- 下载任务
    anyone("add_job"),
    anyone("job_action"),
    anyone("set_variant"),
    anyone("choose_entries"),
    owner("pause_all"),
    owner("resume_all"),
    owner("take_sniffed"),
    owner("probe_link"),
    // ---- 预设
    owner("set_presets"),
    owner("preset_check"),
    owner("preset_trial"),
    // ---- 后台任务
    owner("task_cancel"),
    owner("task_convert"),
    owner("task_subtitle"),
    owner("task_trim"),
    owner("task_cut_lines"),
    owner("task_concat"),
    // ---- 素材库
    owner("library_count"),
    anyone("library_query"),
    anyone("library_get"),
    owner("library_tags"),
    owner("library_remove"),
    owner("library_remove_missing"),
    anyone("library_cues"),
    anyone("library_cues_search"),
    owner("library_find_url"),
    owner("library_import"),
    owner("library_frames"),
    anyone("library_waveform"),
    owner("subtitle_tracks"),
    owner("site_snapshot"),
    // ---- 简单剪辑（1.0）：读写剪辑方案、按方案导出、时间轴的关键帧和小图。
    // 手机（Lan）放开了读写方案、关键帧（还有上面的波形）：回去的东西里没有路径。
    // 按方案导出、时间轴的小图回的是电脑上的路径，这个入口先不给手机：`captae-remote` 里另有不带路径的写法
    // （`/v1/exports`、`/v1/library/{id}/frame`），这里要放开得先在 `guard.rs` 的 `shape` 里把路径去掉
    anyone("edl_get"),
    anyone("edl_set"),
    owner("task_export_edl"),
    anyone("library_keyframes"),
    owner("library_frames_at"),
    // ---- 分类
    anyone("library_categories"),
    owner("category_save"),
    owner("category_delete"),
    owner("category_merge"),
    owner("category_reorder"),
    owner("asset_set_category"),
    owner("categorize_estimate"),
    owner("categorize_propose"),
    owner("categorize_apply"),
    owner("categorize_discard"),
    owner("categorize_rest"),
    owner("ai_tags_clear"),
    owner("llm_test"),
    // ---- 订阅
    owner("subs_list"),
    owner("sub_add"),
    owner("sub_update"),
    owner("sub_remove"),
    owner("sub_check"),
    owner("sub_item"),
    // ---- 登录状态
    owner("login_sites"),
    owner("login_logout"),
    // ---- 搜画面（1.0 第 2 阶段 C 块）：查是只读的，手机也能调（回去的东西里没有电脑上的路径）；开关、暂停、下载模型只有主人能调
    anyone("library_frames_search"),
    owner("frame_index_status"),
    owner("frame_index_set"),
];

/// 这个入口能不能调这条命令。表里没有的命令谁都不能调
pub fn allowed(entry: Entry, cmd: &str) -> bool {
    COMMANDS.iter().any(|c| c.name == cmd && c.entries.contains(&entry))
}

/// 这个入口能不能连事件通道（`GET /events`）、能不能按路径取文件（`GET /files`）。
/// 手机不能：事件里有完整的设置和电脑上的路径，`captae-remote` 给手机的是筛过的事件、按素材编号取的文件
pub fn full_access(entry: Entry) -> bool {
    matches!(entry, Desktop | Web)
}

/// 桌面端另外 62 条 Tauri 命令不在表里（等于拒绝）：它们要的是用户面前那台电脑的窗口、访达、剪贴板、浏览器，在服务器上没有意义。
/// 这里记着每一条在网页版（第 3 阶段）换成什么，`(命令, 换成什么)`
pub const ELSEWHERE: &[(&str, &str)] = &[
    ("reveal", "没有访达。素材详情里换成「下载到这台设备」（GET /files?p=…&dl=1）"),
    ("open_path", "同上；网页、图片这类在浏览器的新标签页里打开（GET /files?p=…）"),
    ("open_licenses", "没有本机文件夹可开。许可证全文由服务器给一页（第 3 阶段随镜像带上 licenses/）"),
    ("open_url", "前端直接 window.open，不问服务器"),
    ("copy_text", "浏览器的剪贴板接口 navigator.clipboard（要 HTTPS 或 localhost）"),
    ("read_clipboard", "浏览器的剪贴板接口；读不了时让用户自己粘贴"),
    ("clip_check", "去掉：剪贴板在用户的电脑上，服务器看不到，「复制链接时问我」这个设置在网页版里藏掉"),
    ("copy_files", "去掉：浏览器不能把服务器上的文件放进本机剪贴板，用「下载到这台设备」"),
    ("drag_link", "浏览器 drop 事件里的链接（dataTransfer 的 text/uri-list）"),
    ("window_ctl", "去掉：没有窗口，网页版不画窗口按钮"),
    ("close_choice", "去掉：没有窗口可关，也没有托盘（issue #13）"),
    ("choose_save_dir", "去掉：保存位置固定在数据卷里，设置里只读、带用量条"),
    ("choose_job_dir", "去掉，同上：网页版不能给单个下载选文件夹，「每次下载都问我存到哪」这个设置也藏掉"),
    ("pick_folder", "去掉：预设的「移动到指定文件夹」在网页版里改成填数据卷里的子文件夹"),
    ("pick_audio_file", "换成上传：「换一段声音」先把文件传到服务器"),
    ("media_src", "不需要：这是 Linux 桌面端的本机播放服务，网页版直接用 GET /files"),
    ("extension_path", "去掉：插件装在用户的浏览器里，和服务器无关"),
    ("extension_install_help", "去掉，同上"),
    ("extension_status", "换成插件里的「我的 Captae 服务器」：插件用通行密钥登录一次换设备令牌，状态由插件自己显示"),
    ("extension_register", "去掉：插件宿主是本机的东西"),
    ("extension_test", "去掉，同上"),
    ("login_open", "没有登录窗口。换成设置 › 已登录的网站：上传 cookies.txt，或者由浏览器插件把某个网站的 cookies 交给服务器"),
    ("login_close", "去掉，同上"),
    ("login_bar_state", "去掉，同上"),
    ("login_done", "去掉，同上"),
    ("login_cancel", "去掉，同上"),
    ("login_browser", "去掉，同上（插件交 cookies 那条路在网页版里是主要的做法）"),
    ("login_show_extension", "去掉，同上"),
    ("login_import_cookies", "桌面端是选文件、写进登录窗口的存储；网页版在设置 › 已登录的网站里上传 cookies.txt（服务器自己的 cookies_upload）"),
    ("app_update_status", "换成设置 › 关于：显示镜像版本和有没有新版，怎么更新写在说明里"),
    ("app_update_check", "同上"),
    ("app_update_download", "去掉：更新是换镜像，不在界面里做"),
    ("app_update_restart", "去掉，同上"),
    ("community", "去掉：打开时的入群邀请只在桌面端弹，网页版的主人从仓库的说明里找得到"),
    ("mcp_status", "去掉：网页版 1.0 不做 AI 助手连服务器，这一页和侧栏的入口藏掉"),
    ("mcp_config_plan", "去掉，同上（它改的是用户电脑上别的程序的配置文件）"),
    ("mcp_config_write", "去掉，同上"),
    ("agent_info", "去掉，同上"),
    ("export_skill", "去掉，同上"),
    ("site_open", "回放服务挂到服务器同一个端口的某个路径下、过会话检查，前端在新标签页打开"),
    ("site_open_project", "同上"),
    ("site_project_dir", "去掉：返回的是服务器上的路径，网页版用上一条的预览地址"),
    ("remote_status", "换成网页上的手机配对：设置 › 手机里出二维码，手机扫了以后拿设备令牌走公网入口"),
    ("remote_enable", "同上（局域网广播在服务器上没有意义）"),
    ("remote_pairing", "同上"),
    ("remote_revoke", "同上：在设置 › 手机里撤销设备"),
    ("library_trash", "没有废纸篓。换成直接删文件：先确认，几秒内能撤销"),
    // ---- 素材库多选以后一起移到废纸篓（GitHub issue #21）
    ("library_trash_many", "没有废纸篓。网页版的界面一条条调 library_trash（服务器上是直接删），每次请求都短、不怕被代理掐断"),
    ("library_share", "结果原来放进剪贴板；网页版把整理好的文字稿和关键帧打包给下载"),
    // ---- 1.0 第 2 阶段 A 块：播放器（桌面端的 libmpv 和主窗口里的原生画面层）。网页版用浏览器的 <video>，这五条都用不上
    ("player_open", "不需要：网页版用浏览器的 <video>（GET /files?p=… 带 Range），打得开打不开由浏览器说"),
    ("player_close", "不需要，同上：<video> 摘掉就停了"),
    ("player_cmd", "不需要，同上：播放暂停、跳转、倍速、音量直接操作 <video>；逐帧按帧率挪 currentTime；字幕由页面按逐句字幕画，换音轨没有"),
    ("player_rect", "不需要：没有原生画面层，<video> 就在页面里"),
    ("player_shot", "网页版 1.0 不做截一帧（按钮藏掉）；以后做的话由服务器用 ffmpeg 按秒数截"),
    // ---- 加入 Apple Music（M2）：只有 Mac 版桌面端有（ShazamKit 按 App ID 认身份、Apple 事件算在发它的进程头上，见 docs/DESIGN.md 6.4），只在 macOS 注册
    ("music_prepare", "网页版没有 Apple Music"),
    ("task_music_add", "网页版没有 Apple Music"),
    ("music_reveal", "网页版没有 Apple Music"),
    ("music_permission", "网页版没有 Apple Music"),
    ("music_open_privacy", "网页版没有 Apple Music"),
    ("pick_image_file", "网页版没有 Apple Music（这是「换一张封面 › 从文件选…」用的系统选文件窗口）"),
    // ---- M2 到这里
    // ---- M3：加入 Apple Music 在本机对歌词时间的组件（只在 macOS 编）
    ("music_pack_install", "网页版没有 Apple Music"),
    ("music_pack_remove", "网页版没有 Apple Music"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sane() {
        assert_eq!(COMMANDS.len(), 70, "S3 归的类 26 + 33，加 1.0 新加的 engine_parts、简单剪辑的 5 条、搜画面的 3 条、批量清掉失效素材的 1 条、选清晰度和格式的 probe_link");
        assert_eq!(ELSEWHERE.len(), 62, "S3 归的类：服务器上没有意义的 43 条，加 1.0 新加的 open_licenses 和播放器的 5 条，加入 Apple Music 的 6 条（M2）和 2 条（M3），多选移到废纸篓 1 条（issue #21），导入 cookies.txt 1 条（issue #17），用户交流群 1 条，每次下载都问存到哪 1 条，关窗口时留在后台 1 条（issue #13）");
        let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.name).chain(ELSEWHERE.iter().map(|c| c.0)).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!((n, names.len()), (132, 132), "132 条 Tauri 命令每条只归一类（加入 Apple Music：M2 加了 6 条、M3 加了 2 条，只在 macOS 注册；issue #21 加了 library_trash_many，issue #17 加了 login_import_cookies；用户交流群加了 community；批量清掉失效素材加了 library_remove_missing；选清晰度和格式加了 probe_link；每次下载都问存到哪加了 choose_job_dir；issue #13 加了 close_choice）");
        // 桌面端什么都能调；手机能调的网页版都能调
        for c in COMMANDS {
            assert!(c.entries.contains(&Desktop), "{}", c.name);
            assert!(!c.entries.contains(&Lan) || c.entries.contains(&Web), "{}", c.name);
        }
        // 这 61 条谁都调不到
        for (name, how) in ELSEWHERE {
            assert!(!how.is_empty());
            for e in [Desktop, Lan, Web] {
                assert!(!allowed(e, name), "{name}");
            }
        }
    }

    #[test]
    fn lan_is_the_remote_allow_list_plus_read_only_extras() {
        let lan: Vec<&str> = COMMANDS.iter().filter(|c| c.entries.contains(&Lan)).map(|c| c.name).collect();
        assert_eq!(lan, ["add_job", "job_action", "set_variant", "choose_entries", "library_query", "library_get", "library_cues", "library_cues_search", "library_waveform", "edl_get", "edl_set", "library_keyframes", "library_categories", "library_frames_search"]);
        for cmd in ["set_settings", "library_remove", "library_remove_missing", "boot", "task_convert", "category_delete", "sub_add", "login_logout", "library_import", "set_presets", "task_export_edl", "library_frames_at", "task_cancel", "frame_index_set", "frame_index_status"] {
            assert!(allowed(Web, cmd) && allowed(Desktop, cmd) && !allowed(Lan, cmd), "{cmd}");
        }
        assert!(!allowed(Web, "no_such_command") && !allowed(Desktop, ""));
        assert!(full_access(Web) && full_access(Desktop) && !full_access(Lan));
    }
}
