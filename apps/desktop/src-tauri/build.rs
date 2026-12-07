//! 编译前先生成 Info.plist 的各语言说明，再交给 tauri-build。

use std::path::Path;

/// Info.plist 里要翻译的说明：键和原文（原文要和 src/remote_cmds.rs 的 LOCAL_NETWORK_USAGE、src/music_mac.rs 的 APPLE_EVENTS_USAGE 一样，测试会核对）
const KEYS: &[(&str, &str)] = &[
    ("NSLocalNetworkUsageDescription", "让同一个 Wi-Fi 下配对过的手机找到这台电脑"),
    // 加入 Apple Music（M2）：第一次加入时系统问「是否允许 Captae 控制『音乐』」的窗口里的说明
    ("NSAppleEventsUsageDescription", "让 Captae 把下载的歌加进「音乐」"),
];

/// 词表的语言 → macOS 的 .lproj 名。简体中文就是原文；繁体中文缺译文时退回原文，其他语言退回英文（和 i18n.rs 一样）
const LANGS: &[(&str, &str)] = &[("en", "en"), ("zh-CN", "zh-Hans"), ("zh-TW", "zh-Hant"), ("ja", "ja"), ("ko", "ko"), ("es", "es"), ("fr", "fr"), ("de", "de")];

fn catalog(lang: &str) -> serde_json::Value {
    let p = format!("../../../crates/captae-core/locales/{lang}/app.json");
    println!("cargo:rerun-if-changed={p}");
    std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// 生成 gen/infoplist/<语言>.lproj/InfoPlist.strings，tauri.conf.json 的 bundle.resources 把它们放进 Contents/Resources/
fn infoplist_strings() {
    let en = catalog("en");
    for (lang, lproj) in LANGS {
        let cat = if *lang == "zh-CN" { serde_json::Value::Null } else { catalog(lang) };
        let mut out = String::from("/* 编译时由 apps/desktop/src-tauri/build.rs 按词表生成，不要手改 */\n");
        for (key, src) in KEYS {
            let text = cat[*src]
                .as_str()
                .or_else(|| if matches!(*lang, "zh-CN" | "zh-TW") { Some(*src) } else { en[*src].as_str() })
                .unwrap_or(src);
            let esc = text.replace('\\', "\\\\").replace('"', "\\\"");
            out.push_str(&format!("\"{key}\" = \"{esc}\";\n"));
        }
        let dir = Path::new("gen/infoplist").join(format!("{lproj}.lproj"));
        std::fs::create_dir_all(&dir).expect("建 gen/infoplist");
        let f = dir.join("InfoPlist.strings");
        // 内容没变不重写，免得每次都触发重新打包资源
        if std::fs::read_to_string(&f).ok().as_deref() != Some(out.as_str()) {
            std::fs::write(&f, out).expect("写 InfoPlist.strings");
        }
    }
}

/// macOS：编译播放器的原生画面层（src/player/native.m）。libmpv 不在这里链接，运行时才加载（src/player/mpv.rs）
fn player_native() {
    println!("cargo:rerun-if-changed=src/player/native.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new()
        .file("src/player/native.m")
        .flag("-fobjc-arc")
        // macOS 上 OpenGL（10.14 起）和 CVDisplayLink（15 起）都标了弃用，mpv 的渲染接口在 macOS 上只有 OpenGL 这一条路，见 docs/DESIGN.md 第 9.4 节
        .flag("-Wno-deprecated-declarations")
        .flag("-Wno-unused-parameter")
        .compile("captae_player_native");
    for f in ["Cocoa", "QuartzCore", "OpenGL", "CoreVideo", "WebKit"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
}

/// macOS：编译加入 Apple Music 用到的系统接口（src/music_mac.m：ShazamKit 认歌、查控制「音乐」的权限、在后台打开「音乐」），M2 加的
fn music_native() {
    println!("cargo:rerun-if-changed=src/music_mac.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    cc::Build::new().file("src/music_mac.m").flag("-fobjc-arc").flag("-Wno-unused-parameter").compile("captae_music_native");
    // ShazamKit 从 macOS 12 起就有，Captae 最低 12.3（tauri.conf.json），直接链接
    for f in ["ShazamKit", "AVFoundation", "AppKit", "CoreServices"] {
        println!("cargo:rustc-link-lib=framework={f}");
    }
}

fn main() {
    infoplist_strings();
    player_native();
    music_native();
    tauri_build::build()
}
