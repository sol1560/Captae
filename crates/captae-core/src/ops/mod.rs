//! 各个入口共用的操作：桌面端的 Tauri 命令、`captae-api` 的 HTTP 接口、`captae-remote` 给手机的接口，做同一件事时调的是这里的同一个函数。
//!
//! 1.0 之前这些逻辑写在 `apps/desktop/src-tauri/src/` 的各个 Tauri 命令里，只有桌面端的界面调得到。
//! 现在搬到这里，Tauri 命令只剩一两行的封装（取参数、调这里的函数、把错误变成一句话）。
//! 这个模块不依赖 Tauri，也不依赖核心库的 `desktop` 特性：手机端、以后的服务器程序不开 `desktop` 也能用。
//!
//! 每个函数对应哪条命令写在它的注释里。只有桌面端才做得了的那部分（放行 asset 协议的范围、弹系统的选文件窗口、读写登录窗口的 cookie 存储）
//! 留在桌面端，通过参数传进来（回调、[`login::LoginJar`]）。
//!
//! - [`app`]：启动快照、设置里的各种状态、下载引擎
//! - [`tasks`]：后台任务（转换、字幕、剪辑、剪出句子、拼接、预设试运行）
//! - [`library`]：素材库（查询、标签、移除、逐句字幕、搜台词、查重、胶片条、波形、网站字幕列表、放进素材库）
//! - [`edit`]：简单剪辑（剪辑方案的读写和导出，时间轴要的关键帧、小图、波形）
//! - [`category`]：分类和「用 AI 整理」
//! - [`subs`]：订阅
//! - [`login`]：设置里「已登录的网站」
//! - [`lan`]：给局域网里的手机看的样子（去掉电脑上的路径）和手机能带的字段
//! - [`play`]：手机的系统播放器能不能放一条素材、换个封装的那一份（1.0 第 4 阶段）
//! - [`background`]：启动后在后台做的几件事（订阅定时检查、看直播间、补归类、补逐句字幕）
//! - [`vision`]：搜画面（按一句话查画面、读状态、开关和下载模型）
//! - [`player`]：桌面端播放器（libmpv）里和 Tauri 无关的部分：按素材查路径、外挂字幕、轨道的叫法、截一帧进素材库
//! - [`music`]：加入 Apple Music（只有 Mac 版，加进「音乐」那一步要桌面端）

pub mod app;
pub mod background;
pub mod category;
pub mod edit;
pub mod lan;
pub mod library;
pub mod login;
pub mod music;
pub mod play;
// 1.0 第 2 阶段 A 块：播放器
pub mod player;
pub mod subs;
pub mod tasks;
// 搜画面（1.0 第 2 阶段 C 块）
pub mod vision;
#[cfg(test)]
mod tests;

use crate::library::Asset;
use crate::{tr, Core};
use anyhow::{anyhow, Result};
use std::path::PathBuf;

/// 取一条素材；没有就报「素材不存在」
pub fn asset(core: &Core, id: i64) -> Result<Asset> {
    core.lib.get(id)?.ok_or_else(|| anyhow!(tr!("素材不存在")))
}

/// 取一条素材和它的文件路径；文件已经不在了就报错（转换、剪辑这些要读文件的操作用）
pub fn asset_path(core: &Core, id: i64) -> Result<(Asset, PathBuf)> {
    let a = asset(core, id)?;
    if !a.exists {
        return Err(anyhow!(tr!("文件已经不在了：{path}", path = a.path.display())));
    }
    let p = a.path.clone();
    Ok((a, p))
}
