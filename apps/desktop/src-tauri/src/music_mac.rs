//! 加入 Apple Music 的系统接口（只在 macOS 编）：实现核心库的 [`MusicHost`]，桌面端启动时 `set_host` 登记（main.rs，抖音读网页 `webpage::set_reader` 旁边）。
//! 为什么要在桌面端进程里做、整条怎么走见 docs/DESIGN.md 6.4；验证在维护者本机 `work/apple-music/spikes/s1`（ShazamKit）、`s2`（加进「音乐」）。
//!
//! - 认歌：ShazamKit，`music_mac.m` 里读 WAV、逐段 append 进 `SHSignatureGenerator`、`SHSession` 认。在 tokio 的阻塞线程里等，不占 Tauri 的主线程。
//! - 权限：`AEDeterminePermissionToAutomateTarget`，平时不弹窗地查；加入时还没问过就在阻塞线程里弹窗问、等用户点（这段不算在 Apple 事件的超时里）。
//! - 加入、查有没有、在「音乐」中显示：起 `osascript` 子进程发 AppleScript（S2：子进程的权限算在 Captae 头上；NSAppleScript 只能在主线程用，
//!   「音乐」没开时一次 1.7 秒，会卡窗口）。文件路径、persistent ID 用 `on run argv` 当参数传，不拼进脚本，引号、反斜杠不用转义。
//!   **每个 Apple 事件都带超时**：「音乐」第一次打开时的欢迎窗口会让有的事件一直等下去（M1 在虚拟机里碰到的），超时了明说「『音乐』那边有窗口在等」。
//! - 没被允许时的退路（自动添加文件夹）由核心库做，这里只给位置（[`auto_add_from`]）。

use anyhow::{anyhow, Result};
use captae_core::music::host::{Added, MusicHost, NotAllowed, Perm, ShazamHit};
use captae_core::tr;
use std::ffi::{CStr, CString};
use std::future::Future;
use std::os::raw::{c_char, c_int};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

/// Info.plist 的 `NSAppleEventsUsageDescription`（第一次加入时系统问「是否允许 Captae 控制『音乐』」窗口里的说明）的原文。
/// 这里只为把它标进词表（tr_key!）；build.rs 按这句原文查各语言的译文，生成 `<语言>.lproj/InfoPlist.strings`（照 remote_cmds.rs 的 LOCAL_NETWORK_USAGE）
#[allow(dead_code)]
pub const APPLE_EVENTS_USAGE: &str = captae_core::tr_key!("让 Captae 把下载的歌加进「音乐」");

/// ShazamKit 认一段最多等多久（S1：每段中位 1.1 秒，最慢 9.7 秒）
const SHAZAM_SECS: f64 = 30.0;
/// 在后台打开「音乐」、等它能接 Apple 事件最多多久（S2：没开时 0.23 秒打开）
const LAUNCH_SECS: f64 = 30.0;
/// 加进去那个 Apple 事件的超时：「音乐」要把文件复制进自己的媒体文件夹，大的音乐视频慢（S2：开着时 0.2 秒，音乐视频 0.7 秒）
const ADD_SECS: u64 = 120;
/// 查有没有、在「音乐」中显示的超时
const QUICK_SECS: u64 = 20;
/// 第一次加入时系统窗口问权限，最多等用户多久
const ASK_SECS: u64 = 600;

/// 权限码（`AEDeterminePermissionToAutomateTarget`）
const PERM_OK: c_int = 0;
const PERM_DENIED: c_int = -1743;
const PERM_ASK: c_int = -1744;

extern "C" {
    fn cap_shazam_match(wav: *const c_char, timeout_secs: f64, err: *mut *mut c_char) -> *mut c_char;
    fn cap_music_permission(ask: c_int) -> c_int;
    fn cap_music_running() -> c_int;
    fn cap_music_launch(timeout_secs: f64, detail: *mut *mut c_char) -> c_int;
    fn cap_music_media_folder() -> *mut c_char;
}

/// 接过 music_mac.m 返回的 malloc 字符串（NULL 是没有），用完释放
fn take(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: music_mac.m 返回的都是 strdup 出来的、以 0 结尾的字符串，只在这里释放一次
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { libc::free(p.cast()) };
    Some(s)
}

type Fut<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// 权限码 → 已允许 / 没问过 / 没允许。「音乐」没开（-600）查不了，当「没问过」（PLAN 2.7）
pub fn perm_of(code: i32) -> Perm {
    match code {
        PERM_OK => Perm::Yes,
        PERM_DENIED => Perm::No,
        _ => Perm::Ask,
    }
}

/// 「自动添加到音乐」文件夹：「音乐」偏好里的媒体文件夹（`media-folder-url`，`file://` 开头）后面接 `Automatically Add to Music.localized`；
/// 读不到（「音乐」从没打开过）时用默认的 `~/Music/Music/Media.localized/…`（S2）
pub fn auto_add_from(media_folder_url: Option<&str>, home: &Path) -> PathBuf {
    const DIR: &str = "Automatically Add to Music.localized";
    let media = media_folder_url.and_then(|u| u.strip_prefix("file://")).map(|p| p.strip_prefix("localhost").unwrap_or(p)).and_then(percent_decode).filter(|p| p.starts_with('/'));
    match media {
        Some(p) => PathBuf::from(p).join(DIR),
        None => home.join("Music/Music/Media.localized").join(DIR),
    }
}

/// 网址里的 %XX 换回字节（文件夹名里的空格、中文）；不是合法的 UTF-8 时不认
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

// ───────────────────────── AppleScript ─────────────────────────

/// 加进资料库，再放进播放列表（没有就建；已经在里面就不再放）；读回 persistent ID、「音乐」记的文件位置、媒体类型；音乐视频加完不是 music video 就改过来。
/// 参数：文件、播放列表名、是不是音乐视频（1 / 0）、超时秒数。输出用 ASCII 31 隔开三项
const ADD: &str = r#"on run argv
  set f to POSIX file (item 1 of argv)
  set pl to item 2 of argv
  set wantVideo to ((item 3 of argv) is "1")
  set secs to (item 4 of argv) as integer
  set sep to character id 31
  tell application id "com.apple.Music"
    with timeout of secs seconds
      if not (exists user playlist pl) then make new user playlist with properties {name:pl}
      set t to add f
      set pid to persistent ID of t
      set lt to (first track of library playlist 1 whose persistent ID is pid)
      -- 内容一样的文件「音乐」认得出来、返回原来那首（S2）；这时它可能已经在播放列表里了，不再放一遍（直接 add … to 播放列表会重复）
      if not (exists (some track of user playlist pl whose persistent ID is pid)) then duplicate lt to user playlist pl
      set mk to (media kind of lt) as text
      if wantVideo and mk is not "music video" then
        set media kind of lt to music video
        set mk to (media kind of lt) as text
      end if
      set locAlias to missing value
      try
        set locAlias to location of lt
      end try
    end timeout
  end tell
  -- 换成路径要在 tell 外面做：写在里面会被当成发给「音乐」的命令，报 -1728（M2 在虚拟机里碰到的）
  set loc to ""
  if locAlias is not missing value then
    try
      set loc to POSIX path of locAlias
    end try
  end if
  return pid & sep & loc & sep & mk
end run"#;

/// 这一首还在不在资料库里。参数：persistent ID、超时秒数。输出 true / false
const EXISTS: &str = r#"on run argv
  set pid to item 1 of argv
  set secs to (item 2 of argv) as integer
  tell application id "com.apple.Music"
    with timeout of secs seconds
      return exists (some track of library playlist 1 whose persistent ID is pid)
    end timeout
  end tell
end run"#;

/// 在「音乐」里选中这一首，把「音乐」叫到前面。参数：persistent ID、超时秒数
const REVEAL: &str = r#"on run argv
  set pid to item 1 of argv
  set secs to (item 2 of argv) as integer
  tell application id "com.apple.Music"
    with timeout of secs seconds
      reveal (first track of library playlist 1 whose persistent ID is pid)
      activate
    end timeout
  end tell
end run"#;

/// 起 osascript 跑一段脚本，`args` 交给 `on run argv`。脚本自己带超时；子进程再多等 15 秒还不结束就结束它（当作「音乐」没回应）
async fn osa(script: &str, args: &[&str], secs: u64) -> Result<String> {
    let mut c = tokio::process::Command::new("/usr/bin/osascript");
    c.arg("-e").arg(script).args(args).kill_on_drop(true);
    c.stdin(std::process::Stdio::null());
    let out = match tokio::time::timeout(Duration::from_secs(secs + 15), c.output()).await {
        Ok(r) => r.map_err(|e| anyhow!(tr!("运行不了 osascript：{err}", err = e)))?,
        Err(_) => return Err(osa_error(-1712, "")),
    };
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout);
        // osascript 在结果后面加一个换行；路径本身不会以换行结尾
        return Ok(s.strip_suffix('\n').unwrap_or(&s).to_string());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    tracing::info!("osascript 出错：{}", err.trim());
    Err(osa_error(code_of(&err).unwrap_or(0), &err))
}

/// osascript 报错里最后的错误码：`…execution error: Not authorized to send Apple events to Music. (-1743)`
pub fn code_of(stderr: &str) -> Option<i32> {
    let s = stderr.trim_end();
    let s = s.strip_suffix(')')?;
    let i = s.rfind('(')?;
    s[i + 1..].parse().ok()
}

/// 报错里给人看的那段（去掉前面的「0:123: execution error: 」和后面的错误码）
pub fn message_of(stderr: &str) -> String {
    let s = stderr.trim();
    let s = s.split_once("execution error: ").map(|x| x.1).unwrap_or(s);
    let s = match s.rfind(" (") {
        Some(i) if code_of(s).is_some() => &s[..i],
        _ => s,
    };
    s.trim().to_string()
}

/// 错误码 → 给人看的说法。-1743 是没被允许（核心库认 [`NotAllowed`]，改放进自动添加文件夹）
pub fn osa_error(code: i32, stderr: &str) -> anyhow::Error {
    match code {
        PERM_DENIED => anyhow::Error::new(NotAllowed),
        -1712 => anyhow!(tr!("「音乐」没有回应：那边可能有窗口在等你处理（比如第一次打开时的欢迎窗口）。在「音乐」里关掉它再试")),
        // 按 persistent ID 找不到（-1728 找不到对象、-1719 序号不对）：在「音乐」里删掉了
        -1728 | -1719 => anyhow!(tr!("「音乐」里已经没有这一首了")),
        -600 | -609 => anyhow!(tr!("「音乐」没有在运行")),
        _ => anyhow!(tr!("「音乐」那边出错了：{msg}", msg = message_of(stderr))),
    }
}

/// 加进去以后 osascript 的输出：persistent ID、文件位置（可能是空的）、媒体类型
pub fn parse_added(out: &str) -> Result<Added> {
    let mut it = out.split('\u{1f}');
    let pid = it.next().unwrap_or("").trim().to_string();
    let loc = it.next().unwrap_or("");
    let kind = it.next().unwrap_or("").trim().to_string();
    if pid.is_empty() || !pid.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(anyhow!(tr!("「音乐」没说加进去的是哪一首")));
    }
    Ok(Added { persistent_id: pid, location: (!loc.is_empty()).then(|| PathBuf::from(loc)), media_kind: kind })
}

// ───────────────────────── 系统接口 ─────────────────────────

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| anyhow!("{e}"))
}

async fn perm_code(ask: bool) -> c_int {
    // SAFETY: 只读参数、不留指针
    blocking(move || unsafe { cap_music_permission(ask as c_int) }).await.unwrap_or(-1)
}

fn running() -> bool {
    // SAFETY: 没有参数
    unsafe { cap_music_running() != 0 }
}

/// 在后台打开「音乐」（不抢到前面），等它能接 Apple 事件
async fn launch() -> Result<()> {
    let (code, detail) = blocking(|| {
        let mut d = std::ptr::null_mut();
        // SAFETY: d 由 music_mac.m 填（NULL 或 strdup 的字符串），take 释放
        let c = unsafe { cap_music_launch(LAUNCH_SECS, &mut d) };
        (c, take(d))
    })
    .await?;
    match code {
        0 => Ok(()),
        1 => Err(anyhow!(tr!("这台 Mac 上找不到「音乐」"))),
        2 => Err(anyhow!(tr!("「音乐」打开得太慢，过一会儿再试"))),
        _ => Err(anyhow!(tr!("打不开「音乐」：{err}", err = detail.unwrap_or_default()))),
    }
}

fn shazam_blocking(wav: &Path) -> Result<Option<ShazamHit>> {
    let c = CString::new(wav.as_os_str().as_bytes())?;
    let mut err = std::ptr::null_mut();
    // SAFETY: c 活到调用结束；返回值和 err 由 take 释放
    let out = take(unsafe { cap_shazam_match(c.as_ptr(), SHAZAM_SECS, &mut err) });
    if let Some(e) = take(err) {
        return Err(anyhow!(e));
    }
    match out {
        None => Ok(None),
        Some(j) => Ok(Some(serde_json::from_str(&j)?)),
    }
}

pub struct Host;

impl MusicHost for Host {
    fn shazam(&self, wav: PathBuf) -> Fut<Result<Option<ShazamHit>>> {
        Box::pin(async move { blocking(move || shazam_blocking(&wav)).await? })
    }

    fn permission(&self) -> Fut<Perm> {
        Box::pin(async { perm_of(perm_code(false).await) })
    }

    fn launch(&self) -> Fut<()> {
        Box::pin(async {
            if let Err(e) = launch().await {
                tracing::info!("没能在后台打开「音乐」：{e:#}");
            }
        })
    }

    fn add(&self, file: PathBuf, playlist: String, video: bool) -> Fut<Result<Added>> {
        Box::pin(async move {
            launch().await?;
            // 还没问过：弹系统窗口问、等用户点。在这里先问，等用户的时间不算在 Apple 事件的超时里
            let mut code = perm_code(false).await;
            if code == PERM_ASK {
                tracing::info!("第一次控制「音乐」：等用户在系统窗口里点");
                code = match tokio::time::timeout(Duration::from_secs(ASK_SECS), perm_code(true)).await {
                    Ok(c) => c,
                    Err(_) => return Err(anyhow!(tr!("系统窗口问是否允许 Captae 控制「音乐」，等了 10 分钟没有回答"))),
                };
                tracing::info!("用户回答了：{code}");
            }
            if code == PERM_DENIED {
                return Err(anyhow::Error::new(NotAllowed));
            }
            let f = file.to_string_lossy();
            let secs = ADD_SECS.to_string();
            let out = osa(ADD, &[&f, &playlist, if video { "1" } else { "0" }, &secs], ADD_SECS).await?;
            let a = parse_added(&out)?;
            tracing::info!("加进了「音乐」：{}（{}）", a.persistent_id, a.media_kind);
            Ok(a)
        })
    }

    fn auto_add_dir(&self) -> Option<PathBuf> {
        // SAFETY: 没有参数，返回值由 take 释放
        let url = take(unsafe { cap_music_media_folder() });
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(auto_add_from(url.as_deref(), &home))
    }

    fn exists(&self, persistent_id: String) -> Fut<Result<bool>> {
        Box::pin(async move {
            // 只是看看：「音乐」没开不去打开它，没被允许也不去问（不然打开弹窗就弹系统窗口）。查不了时调用的人当作还在
            if !running() {
                return Err(anyhow!(tr!("「音乐」没有在运行")));
            }
            if perm_code(false).await != PERM_OK {
                return Err(anyhow::Error::new(NotAllowed));
            }
            let secs = QUICK_SECS.to_string();
            let out = osa(EXISTS, &[&persistent_id, &secs], QUICK_SECS).await?;
            Ok(out.trim() == "true")
        })
    }

    fn reveal(&self, persistent_id: String) -> Fut<Result<()>> {
        Box::pin(async move {
            launch().await?;
            let secs = QUICK_SECS.to_string();
            osa(REVEAL, &[&persistent_id, &secs], QUICK_SECS).await?;
            Ok(())
        })
    }

    fn open_privacy(&self) -> Result<()> {
        let ok = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Automation").status()?.success();
        if ok {
            Ok(())
        } else {
            Err(anyhow!(tr!("打不开「系统设置」")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Info.plist 里写的英文和词表一致，build.rs 生成的各语言说明也查得到这句原文，7 种语言都翻了（改说法时几处一起改）
    #[test]
    fn apple_events_usage() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../crates/captae-core/locales");
        let plist = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Info.plist")).unwrap();
        for lang in ["en", "zh-TW", "ja", "ko", "es", "fr", "de"] {
            let cat: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(format!("{root}/{lang}/app.json")).unwrap()).unwrap();
            let text = cat[APPLE_EVENTS_USAGE].as_str().unwrap_or_else(|| panic!("{lang} 的词表里没有这句"));
            assert!(!text.is_empty());
            if lang == "en" {
                assert!(plist.contains(&format!("<key>NSAppleEventsUsageDescription</key>\n\t<string>{text}</string>")), "Info.plist 的 NSAppleEventsUsageDescription 和英文词表不一致");
            }
        }
        assert!(include_str!("../build.rs").contains(&format!("(\"NSAppleEventsUsageDescription\", \"{APPLE_EVENTS_USAGE}\")")), "build.rs 查的原文和这里不一致");
        // 签名时带上的授权：没有它不报错、也不弹窗，用户永远等不到权限窗口（S2）
        let ent = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/entitlements/app.plist")).unwrap();
        assert!(ent.contains("<key>com.apple.security.automation.apple-events</key>\n\t<true/>"));
    }

    #[test]
    fn perms() {
        assert_eq!(perm_of(0), Perm::Yes);
        assert_eq!(perm_of(-1743), Perm::No);
        assert_eq!(perm_of(-1744), Perm::Ask);
        // 「音乐」没开：查不了，当没问过
        assert_eq!(perm_of(-600), Perm::Ask);
        assert_eq!(perm_of(-1), Perm::Ask);
    }

    #[test]
    fn auto_add_folder() {
        let home = Path::new("/Users/测试");
        let want = |p: &str| PathBuf::from(p).join("Automatically Add to Music.localized");
        assert_eq!(auto_add_from(Some("file:///Users/admin/Music/Music/Media.localized/"), home), want("/Users/admin/Music/Music/Media.localized/"));
        // 用户改过媒体文件夹：空格、中文都是 %XX
        assert_eq!(auto_add_from(Some("file:///Volumes/My%20Disk/%E9%9F%B3%E4%B9%90/Media/"), home), want("/Volumes/My Disk/音乐/Media/"));
        assert_eq!(auto_add_from(Some("file://localhost/Users/a/M/"), home), want("/Users/a/M/"));
        // 读不到、不是文件网址、坏了的 %XX：用默认位置
        let def = want("/Users/测试/Music/Music/Media.localized");
        assert_eq!(auto_add_from(None, home), def);
        assert_eq!(auto_add_from(Some("https://example.com/"), home), def);
        assert_eq!(auto_add_from(Some("file:///Users/a/%E9%9F"), home), def);
        assert_eq!(auto_add_from(Some("file:///Users/a/%zz/"), home), def);
        assert_eq!(auto_add_from(Some("file:///Users/a/50%"), home), def);
    }

    #[test]
    fn osascript_output() {
        let a = parse_added("A264200500E7F418\u{1f}/Users/a/Music/Music/Media.localized/Music/周杰倫/葉惠美/03 晴天 (Live) \"版\".m4a\u{1f}song").unwrap();
        assert_eq!(a.persistent_id, "A264200500E7F418");
        assert_eq!(a.location.as_deref(), Some(Path::new("/Users/a/Music/Music/Media.localized/Music/周杰倫/葉惠美/03 晴天 (Live) \"版\".m4a")));
        assert_eq!(a.media_kind, "song");
        let v = parse_added("0123ABCDEF456789\u{1f}\u{1f}music video").unwrap();
        assert_eq!((v.location, v.media_kind.as_str()), (None, "music video"));
        assert!(parse_added("").is_err());
        assert!(parse_added("missing value\u{1f}\u{1f}").is_err());
    }

    #[test]
    fn osascript_errors() {
        let denied = "0:240: execution error: Not authorized to send Apple events to Music. (-1743)\n";
        assert_eq!(code_of(denied), Some(-1743));
        assert!(osa_error(-1743, denied).downcast_ref::<NotAllowed>().is_some());
        let timeout = "51:330: execution error: Music got an error: AppleEvent timed out. (-1712)";
        assert_eq!(code_of(timeout), Some(-1712));
        assert!(osa_error(-1712, timeout).to_string().contains("欢迎窗口"));
        let gone = "84:160: execution error: Music got an error: Can’t get track 1 of library playlist 1 whose persistent ID = \"X\". Invalid index. (-1719)";
        assert_eq!(code_of(gone), Some(-1719));
        assert!(osa_error(-1719, gone).to_string().contains("已经没有"));
        assert_eq!(message_of(gone), "Music got an error: Can’t get track 1 of library playlist 1 whose persistent ID = \"X\". Invalid index.");
        assert_eq!(code_of("syntax error"), None);
        assert_eq!(message_of("syntax error"), "syntax error");
        assert!(osa_error(0, "boom").to_string().contains("boom"));
    }

    /// 参数用 `on run argv` 原样传进脚本：中文、空格、括号、引号、反斜杠都不用转义，也不会被当成脚本（不碰「音乐」，只是本机的 osascript）
    #[tokio::test]
    async fn osascript_args_are_passed_verbatim() {
        let tricky = ["/Users/a/Music/Captae/Apple Music/周杰倫 - 晴天 (Live) 「版」.m4a", r#"/tmp/a "quoted" \ back\slash.m4a"#, "it's & -e 'x'", "Ünïcødé ✓ 🎵"];
        let script = "on run argv\nset sep to character id 31\nset AppleScript's text item delimiters to sep\nreturn argv as text\nend run";
        let out = osa(script, &tricky, 10).await.unwrap();
        assert_eq!(out.split('\u{1f}').collect::<Vec<_>>(), tricky);
        // 三段真正要用的脚本至少编得过（osacompile 只编译，不运行、不发 Apple 事件）
        for (name, s) in [("add", ADD), ("exists", EXISTS), ("reveal", REVEAL)] {
            let dir = tempfile::tempdir().unwrap();
            let src = dir.path().join(format!("{name}.applescript"));
            std::fs::write(&src, s).unwrap();
            let st = std::process::Command::new("/usr/bin/osacompile").arg("-o").arg(dir.path().join(format!("{name}.scpt"))).arg(&src).output().unwrap();
            assert!(st.status.success(), "{name}：{}", String::from_utf8_lossy(&st.stderr));
        }
        // 脚本出错时读得出错误码
        let e = osa("error \"不行\" number -1712", &[], 10).await.unwrap_err();
        assert!(e.to_string().contains("欢迎窗口"), "{e}");
        let e = osa("error \"不让\" number -1743", &[], 10).await.unwrap_err();
        assert!(e.downcast_ref::<NotAllowed>().is_some());
    }
}
