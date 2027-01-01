//! Captae 核心库。桌面端（Tauri）、命令行和 MCP Server 共用。
//!
//! 外部工具（yt-dlp、ffmpeg、aria2、faster-whisper）一律通过子进程调用，
//! 本库不链接它们的代码。

pub mod agent;
pub mod categorize;
pub use sites::channels;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod api;
pub mod clipboard;
pub mod config;
pub mod detect;
pub use sites::douyin;
// 剪辑方案（一条素材留下哪几段）、按方案导出；时间轴要的关键帧、小图、波形
pub mod edl;
pub mod edl_export;
pub mod engine;
pub mod errors;
pub mod ffmpeg;
pub mod flow;
pub mod i18n;
pub mod isaac64;
pub mod library;
// 直播间：隔一会儿看一次有没有开播，开播了自动录（订阅的一种，和 subs.rs 一起用）
pub mod live;
pub mod live_photo;
pub mod llm;
pub mod login;
// 服务器上的登录状态存储（上传的 cookies.txt、插件交的 cookies），crates/captae-server 用
pub mod login_server;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod mcp;
pub mod mcp_prompts;
pub mod model;
// 加入 Apple Music：认歌、找歌词、写标签、加进 macOS「音乐」（加进去那一步只有 Mac 桌面端能做，见 music::host）
pub mod music;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod native_host;
// 自定义文件名（设置里的「文件名」）
pub mod naming;
pub mod net;
// 各个入口（Tauri 命令、captae-api、captae-remote）共用的操作和后台工作，不依赖 desktop 特性
pub mod ops;
// 挑清晰度的规则（只有算术，用 Kani 证过）
pub mod pick;
pub mod playlist;
pub mod presets;
pub mod probe;
// 用 Kani 证的性质（文件名、清晰度挑选），平时不编译，docs/DESIGN.md 11.1
#[cfg(kani)]
mod proofs;
pub mod queue;
pub mod recordings;
pub mod sample;
pub mod share;
// Captae Engine 的站点解析：接口、登记表、各站点的模块（视频号、小红书、抖音、哔哩哔哩，最后是 yt-dlp）
pub mod sites;
// 复刻整站的本机回放服务（axum），只有桌面端用
#[cfg(feature = "desktop")]
pub mod site;
pub mod sniff;
// 去掉 YouTube 视频里的赞助片段（SponsorBlock 的标注）
pub mod sponsor;
// 服务器模式下设置、队列、登录记录、预设存进素材库（别的模式照旧是文件）
pub mod state;
// 「存到哪」：本地卷，或者 S3 兼容的对象存储（服务器模式下由环境变量打开）
pub mod storage;
pub mod subs;
pub mod subtitle;
// 下好的文件里写标题、作者、封面、章节
pub mod tagging;
pub mod tasks;
pub mod timeline;
pub mod tools;
pub mod updater;
pub mod util;
// 搜画面（1.0 第 2 阶段 C 块）：本机的图文向量模型、抽帧和建索引的后台队列、按文字查画面。算向量的那部分在 vision 特性后面
pub mod vision;
// 插件交来的存网页、复刻整站入库（经插件宿主和本机控制接口），只有桌面端用
#[cfg(feature = "desktop")]
pub mod web;
pub mod webpage;
pub use sites::xiaohongshu;
pub mod whisper_setup;

pub use config::{Paths, Settings};
pub use model::*;
pub use queue::{Core, Options};
