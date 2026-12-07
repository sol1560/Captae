//! 在本机对歌词时间（计划 M3：`scripts/captae_align.py`、语音识别的环境、「更准的对时间」组件）。
//!
//! 这一步（M1）只定接口：[`available`] 现在总是假的，[`align`] 报「还不能在本机对时间」。
//! 加入时选了「在本机对时间」而对不了的，`music::add` 退回只放文字，结果里照实写。

use super::lyrics::Lyrics;
use crate::{tr, Core};
use anyhow::{bail, Result};
use std::path::Path;

/// 能不能在本机对时间（M3 以后：装了语音识别）
pub fn available(_core: &Core) -> bool {
    false
}

/// 把 `lyrics` 的文字对到 `audio` 上，回带时间的歌词。只想对其中几行时 `only` 给行号
pub async fn align(_core: &Core, _audio: &Path, _lyrics: &Lyrics, _lang: Option<&str>, _only: Option<&[usize]>, _on: impl FnMut(f64)) -> Result<Lyrics> {
    bail!(tr!("还不能在本机对歌词时间"))
}
