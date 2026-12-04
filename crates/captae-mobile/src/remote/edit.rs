//! 1.0 第 4 阶段加给 `RemoteHub` 的：这台电脑会什么（能力）、分类、逐句字幕、搜台词、剪辑方案、时间轴的关键帧 / 小图 / 波形、
//! 按方案导出、系统播放器能不能放和边下边播要的那一段段数据。接入说明见 crates/captae-mobile/REMOTE.md 第 13 节。
//!
//! 新 App 会连到旧的电脑端（0.5.0）：它对不认识的地址回 403、对带了新参数的请求整个回 400。所以这里每一条都先看电脑报没报对应的能力
//! （`GET /v1/info` 的 `caps`，连上时问一次、记在 computers.json 里），没报就不发请求，回 `too_old`；界面按 `has_capability` 决定出不出入口。

use super::convert::{self, code};
use super::RemoteHub;
use crate::edit::{CueSheet, MobileCue, MobileEdl};
use crate::{CancelToken, MobileAsset, MobileError};
use captae_core::tr;
use captae_remote::client::Client;
use captae_remote::proto::{cap, ExportReq};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

/// 电脑端会的一件事（电脑在 `/v1/info` 里报名字）。0.5.0 的电脑端一样都不报
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Capability {
    /// 素材库的分类：`remote_categories`，`LibraryQuery.category`
    Categories,
    /// 某条素材的逐句字幕：`remote_cues`
    Cues,
    /// 搜台词：`remote_cues_search`
    CuesSearch,
    /// 发任务时只下一段：`SendOptions.section`
    Section,
    /// 读写剪辑方案：`remote_edl_get` / `remote_edl_set`
    Edl,
    /// 时间轴的关键帧、小图、带范围的波形
    Timeline,
    /// 按剪辑方案在电脑上导出
    Export,
    /// 系统播放器能不能放、换封装的那一份：`remote_playable`、`remote_prepare`
    Playable,
    /// 画面搜索：`remote_frames_search`（电脑端的地址在搜索那一块里，合进来以后才会报）
    FramesSearch,
}

impl Capability {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Capability::Categories => cap::CATEGORIES,
            Capability::Cues => cap::CUES,
            Capability::CuesSearch => cap::CUES_SEARCH,
            Capability::Section => cap::SECTION,
            Capability::Edl => cap::EDL,
            Capability::Timeline => cap::TIMELINE,
            Capability::Export => cap::EXPORT,
            Capability::Playable => cap::PLAYABLE,
            Capability::FramesSearch => cap::FRAMES_SEARCH,
        }
    }
}

/// 电脑素材库里的一个分类
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteCategory {
    pub id: i64,
    pub name: String,
    pub description: String,
    /// 这一类里有几条
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteCategories {
    pub items: Vec<RemoteCategory>,
    /// 未分类的有几条（`LibraryQuery.category = 0` 查它们）
    pub uncategorized: u64,
}

/// 搜台词：一条素材里说到的几句
#[derive(Debug, Clone, uniffi::Record)]
pub struct CueGroup {
    pub asset: MobileAsset,
    /// 前几句（按时间）
    pub lines: Vec<MobileCue>,
    /// 这条素材里还有几句没列出来
    pub more: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct CueSearch {
    /// 一共几句
    pub total: u64,
    /// 几条素材
    pub assets: u64,
    pub groups: Vec<CueGroup>,
}

/// 画面搜索：一条素材里画面相近的一帧
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct FrameHit {
    /// 第几秒
    pub at: f64,
    /// 相似度（只用来排序，界面上不显示）
    pub score: f64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FrameGroup {
    pub asset: MobileAsset,
    pub hits: Vec<FrameHit>,
    pub more: u64,
}

/// 画面搜索的结果。`status` 是电脑那边的状态原样带过来（模型没下、还在建索引时没有结果，界面写一行说明）
#[derive(Debug, Clone, uniffi::Record)]
pub struct FrameSearch {
    pub status: String,
    pub total: u64,
    pub groups: Vec<FrameGroup>,
}

/// 关键帧的位置（秒，升序）。`keys.len() < total` 说明只给了一截（`from`–`to`），别的按范围再要
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MobileKeyframes {
    pub keys: Vec<f64>,
    pub total: u64,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ExportState {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// 在电脑上按剪辑方案导出的一次任务（这台或别的手机发起的）
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RemoteExport {
    /// 任务编号（取消时用）
    pub id: u64,
    /// 哪台电脑
    pub device: String,
    /// 导的是哪条素材
    pub asset_id: Option<i64>,
    /// 「导出「Sintel」的 3 段」（电脑那边按电脑的语言生成的）
    pub title: String,
    /// 0–100
    pub percent: f64,
    pub state: ExportState,
    /// 做到第几段、共几段
    pub step: Option<u32>,
    pub steps: Option<u32>,
    pub note: Option<String>,
    /// 没成功的原因（给人看的一句话）
    pub error: Option<String>,
    /// 做完以后：几个文件、一共多长
    pub files: Option<u32>,
    pub seconds: Option<f64>,
    /// 做完、进了电脑的素材库以后：新素材的编号
    pub asset_ids: Vec<i64>,
}

/// 系统播放器能不能放电脑上的这条素材
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayMode {
    /// 直接能放：按素材编号一段段取原文件
    Direct,
    /// 换个封装就能放：先 `remote_prepare`，换好以后一段段取换好的那一份
    Remux,
    /// 编码就不认：放不了，给「存到手机」这类别的去处
    No,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Playability {
    /// 按 iOS 的系统播放器判断的
    pub mode: PlayMode,
    /// 放不了、要换封装的原因：video / audio / container / image
    pub reason: Option<String>,
    /// 封装和编码（ffprobe 的叫法）。Android 的播放器认得更多，可以按这几项自己判断
    pub container: String,
    pub video: Option<String>,
    pub audio: Option<String>,
    /// 原文件多大
    pub bytes: u64,
}

/// 换封装的那一份准备到哪了
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PrepareProgress {
    pub ready: bool,
    /// 0–100
    pub percent: f64,
    /// 换好的那一份多大，换好了才有
    pub bytes: Option<u64>,
}

/// 素材文件的一段
#[derive(Debug, Clone, uniffi::Record)]
pub struct MediaChunk {
    pub data: Vec<u8>,
    /// 整个文件多大
    pub total: u64,
}

/// 1.0 加的事件。和 `RemoteListener` 分开，是为了不给老的回调接口加方法（已有的实现不用改）
#[uniffi::export(with_foreign)]
pub trait RemoteEditListener: Send + Sync {
    /// 一次导出变了（进度、做完、出错、取消）。进度最多每 150 毫秒一次
    fn on_export(&self, export: RemoteExport);
    /// 这台电脑会什么变了（刚连上问到了、电脑端更新了）：重新调 `has_capability`，该出的入口出来、该收的收起来
    fn on_capabilities(&self, device: String);
}

fn too_old() -> MobileError {
    convert::coded(code::TOO_OLD, tr!("这台电脑上的 Captae 版本太旧，做不了这件事。先把电脑上的 Captae 更新到最新"))
}

fn cue(v: &Value) -> Option<MobileCue> {
    Some(MobileCue { start: v["start"].as_f64()?, end: v["end"].as_f64()?, text: v["text"].as_str()?.to_string() })
}

fn cues(v: &Value) -> Vec<MobileCue> {
    v.as_array().map(|a| a.iter().filter_map(cue).collect()).unwrap_or_default()
}

pub(super) fn export(device: &str, v: &Value) -> Option<RemoteExport> {
    let state = match v["st"].as_str()? {
        "run" => ExportState::Running,
        "ok" => ExportState::Done,
        "cancel" => ExportState::Cancelled,
        _ => ExportState::Failed,
    };
    let n = |x: &Value| x.as_u64().map(|n| n.min(u32::MAX as u64) as u32);
    Some(RemoteExport {
        id: v["id"].as_u64()?,
        device: device.to_string(),
        asset_id: v["assetId"].as_i64(),
        title: v["title"].as_str().unwrap_or_default().to_string(),
        percent: v["pct"].as_f64().unwrap_or(0.0),
        state,
        step: n(&v["step"][0]),
        steps: n(&v["step"][1]),
        note: v["note"].as_str().map(str::to_string),
        error: (state == ExportState::Failed).then(|| v["err"].as_str().filter(|e| !e.is_empty()).map(str::to_string).unwrap_or_else(|| tr!("这次导出没有成功"))),
        files: n(&v["files"]),
        seconds: v["secs"].as_f64(),
        asset_ids: v["assetIds"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default(),
    })
}

impl RemoteHub {
    pub(super) fn has_cap(&self, fp: &str, name: &str) -> bool {
        self.state.lock().unwrap().find(fp).is_some_and(|c| c.info.caps.iter().any(|x| x == name))
    }

    fn emit_edit(&self, f: impl FnOnce(&dyn RemoteEditListener)) {
        let l = self.edit_listener.lock().unwrap().clone();
        if let Some(l) = l {
            f(l.as_ref());
        }
    }

    /// 记下电脑报的版本和能力（`/v1/info`）。变了就存盘、回调
    pub(super) fn store_info(&self, fp: &str, info: &Value) {
        let caps: Vec<String> = info["caps"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let version = info["version"].as_str().unwrap_or_default().to_string();
        let changed = {
            let mut st = self.state.lock().unwrap();
            let Some(c) = st.find_mut(fp) else { return };
            c.caps_fresh = true;
            let changed = c.info.caps != caps || c.info.version != version;
            if changed {
                c.info.caps = caps;
                c.info.version = version;
                self.save_computers(&st);
            }
            changed
        };
        if changed {
            self.emit_edit(|l| l.on_capabilities(fp.to_string()));
            self.emit_device(fp);
        }
    }

    /// 刚连上：问一次电脑会什么，再把等它上线的任务发出去（带「只下一段」的要先知道电脑认不认）；电脑会导出的话把导出的任务也对一遍
    pub(super) fn load_info(&self, fp: &str, client: Arc<Client>) {
        let (weak, fp) = (self.me.clone(), fp.to_string());
        self.core.rt.spawn(async move {
            let info = client.info().await;
            let Some(hub) = weak.upgrade() else { return };
            match &info {
                Ok(v) => hub.store_info(&fp, v),
                Err(e) => tracing::debug!("没问到电脑会什么（{fp}）：{e:#}"),
            }
            hub.flush(&fp);
            if hub.has_cap(&fp, cap::EXPORT) {
                if let Ok(list) = client.exports().await {
                    {
                        let mut st = hub.state.lock().unwrap();
                        if let Some(c) = st.find_mut(&fp) {
                            c.exports = list.iter().filter_map(|v| Some((v["id"].as_u64()?, v.clone()))).collect();
                        }
                    }
                    for e in list.iter().filter_map(|v| export(&fp, v)) {
                        hub.emit_edit(|l| l.on_export(e));
                    }
                }
            }
        });
    }

    /// 实时事件里的一条导出
    pub(super) fn export_event(&self, fp: &str, v: Value) {
        let Some(e) = export(fp, &v) else { return };
        {
            let mut st = self.state.lock().unwrap();
            let Some(c) = st.find_mut(fp) else { return };
            c.exports.insert(e.id, v);
            // 只留最近的 30 个
            while c.exports.len() > 30 {
                let Some(first) = c.exports.keys().next().copied() else { break };
                c.exports.remove(&first);
            }
        }
        self.emit_edit(|l| l.on_export(e));
    }

    /// 电脑会不会这件事；这次连上以后还没问过的先问一次（App 在后台临时调、刚连上还没问到）。不会就回 `too_old`，不发请求
    pub(super) async fn need(&self, fp: &str, name: &str) -> Result<(), MobileError> {
        if self.has_cap(fp, name) {
            return Ok(());
        }
        let fresh = self.state.lock().unwrap().find(fp).ok_or_else(super::no_device)?.caps_fresh;
        if !fresh {
            let info = self.call(fp, |c| async move { c.info().await }).await?;
            self.store_info(fp, &info);
        }
        if self.has_cap(fp, name) {
            Ok(())
        } else {
            Err(self.say(fp, too_old()))
        }
    }

    fn frame_path(&self, fp: &str, id: i64, version: u64, tier_ms: u64, index: u64) -> PathBuf {
        self.cache.join("captae-remote-frames").join(fp).join(format!("{id}-{version}")).join(format!("{tier_ms}-{index}.jpg"))
    }
}

#[uniffi::export]
impl RemoteHub {
    /// 设置 1.0 加的那几样事件的回调（再设一次换掉上一个）
    pub fn set_edit_listener(&self, listener: Arc<dyn RemoteEditListener>) {
        *self.edit_listener.lock().unwrap() = Some(listener);
    }

    /// 这台电脑会不会这件事（不联网：用的是最近一次连上时问到的，存在 computers.json 里，电脑离线时也答得出）。
    /// 界面按它决定出不出对应的入口；0.5.0 的电脑端全是 false
    pub fn has_capability(&self, device: String, capability: Capability) -> bool {
        self.has_cap(&device, capability.name())
    }

    /// 电脑上 Captae 的版本（最近一次连上时问到的；没连上过是空的）
    pub fn computer_version(&self, device: String) -> String {
        self.state.lock().unwrap().find(&device).map(|c| c.info.version.clone()).unwrap_or_default()
    }

    // ------------------------------------------------------------------ 分类、逐句字幕、搜索

    /// 电脑素材库的分类（各带条数）和未分类的条数
    pub async fn remote_categories(&self, device: String) -> Result<RemoteCategories, MobileError> {
        self.need(&device, cap::CATEGORIES).await?;
        let v = self.call(&device, |c| async move { c.categories().await }).await?;
        let items = v["items"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| Some(RemoteCategory { id: x["id"].as_i64()?, name: x["name"].as_str()?.to_string(), description: x["desc"].as_str().unwrap_or_default().to_string(), count: x["count"].as_u64().unwrap_or(0) })).collect())
            .unwrap_or_default();
        Ok(RemoteCategories { items, uncategorized: v["none"].as_u64().unwrap_or(0) })
    }

    /// 电脑上某条素材的逐句字幕。`lang` 不给是原文那一份；没有逐句字幕时 `cues` 是空的
    pub async fn remote_cues(&self, device: String, id: i64, lang: Option<String>) -> Result<CueSheet, MobileError> {
        self.need(&device, cap::CUES).await?;
        let v = self.call(&device, move |c| async move { c.cues(id, lang.as_deref()).await }).await?;
        Ok(CueSheet {
            lang: v["lang"].as_str().unwrap_or_default().to_string(),
            langs: v["langs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            cues: cues(&v["cues"]),
        })
    }

    /// 在电脑上搜台词：哪些素材的哪几句里有这几个字。`kind` 是 video / audio（不给就都找），`per` 是每条素材给前几句（0 = 默认 3）
    pub async fn remote_cues_search(&self, device: String, query: String, kind: Option<String>, per: u32) -> Result<CueSearch, MobileError> {
        self.need(&device, cap::CUES_SEARCH).await?;
        let v = self.call(&device, move |c| async move { c.cues_search(&query, kind.as_deref(), (per > 0).then_some(per as usize)).await }).await?;
        let groups = v["groups"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|g| {
                        let id = g["asset"]["id"].as_i64()?;
                        Some(CueGroup { asset: convert::asset(&g["asset"], self.cached_thumb(&device, id))?, lines: cues(&g["lines"]), more: g["more"].as_u64().unwrap_or(0) })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(CueSearch { total: v["total"].as_u64().unwrap_or(0), assets: v["assets"].as_u64().unwrap_or(0), groups })
    }

    /// 在电脑上按画面内容搜（「有猫的镜头」）。电脑报了 `FramesSearch` 这项能力才有；小图用 `remote_frame` 按时间取
    pub async fn remote_frames_search(&self, device: String, query: String, kind: Option<String>) -> Result<FrameSearch, MobileError> {
        self.need(&device, cap::FRAMES_SEARCH).await?;
        let v = self.call(&device, move |c| async move { c.frames_search(&query, kind.as_deref()).await }).await?;
        let groups = v["groups"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|g| {
                        let id = g["asset"]["id"].as_i64()?;
                        let hits = g["hits"].as_array().map(|h| h.iter().filter_map(|x| Some(FrameHit { at: x["at"].as_f64()?, score: x["score"].as_f64().unwrap_or(0.0) })).collect()).unwrap_or_default();
                        Some(FrameGroup { asset: convert::asset(&g["asset"], self.cached_thumb(&device, id))?, hits, more: g["more"].as_u64().unwrap_or(0) })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(FrameSearch { status: v["status"].as_str().unwrap_or_default().to_string(), total: v["total"].as_u64().unwrap_or(0), groups })
    }

    // ------------------------------------------------------------------ 剪辑方案、时间轴

    /// 电脑上这条素材的剪辑方案；没存过回默认的。桌面端打开同一条素材看到的是同一份
    pub async fn remote_edl_get(&self, device: String, id: i64) -> Result<MobileEdl, MobileError> {
        self.need(&device, cap::EDL).await?;
        let v = self.call(&device, move |c| async move { c.edl_get(id).await }).await?;
        let e: captae_core::edl::Edl = serde_json::from_value(v).map_err(|e| crate::types::to_mobile(&e.into(), ""))?;
        Ok(MobileEdl::from(&e))
    }

    /// 把剪辑方案存回电脑（整份换掉：手机和桌面端同时改时后写的算数，不合并）。回电脑存下的那一份
    pub async fn remote_edl_set(&self, device: String, id: i64, edl: MobileEdl) -> Result<MobileEdl, MobileError> {
        self.need(&device, cap::EDL).await?;
        let body = serde_json::to_value(edl.core()).map_err(|e| crate::types::to_mobile(&e.into(), ""))?;
        let v = self.call(&device, move |c| async move { c.edl_set(id, &body).await }).await?;
        let e: captae_core::edl::Edl = serde_json::from_value(v).map_err(|e| crate::types::to_mobile(&e.into(), ""))?;
        Ok(MobileEdl::from(&e))
    }

    /// 关键帧的位置。不带范围是整条的（太多时只给前两万个）；带 `from` / `to` 是这一截里的，两头各多带一个
    pub async fn remote_keyframes(&self, device: String, id: i64, from: Option<f64>, to: Option<f64>) -> Result<MobileKeyframes, MobileError> {
        self.need(&device, cap::TIMELINE).await?;
        let v = self.call(&device, move |c| async move { c.keyframes(id, from, to).await }).await?;
        Ok(MobileKeyframes {
            keys: v["keys"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default(),
            total: v["total"].as_u64().unwrap_or(0),
            from: v["from"].as_f64().unwrap_or(0.0),
            to: v["to"].as_f64().unwrap_or(0.0),
        })
    }

    /// 时间轴的一张小图，返回缓存在手机上的文件路径（`frame_plan` 给的 `tier_ms` 和格子的 `index`）。
    /// 取过的直接给（`<缓存目录>/captae-remote-frames/`，系统清掉了下次再取）；`version` 用来认电脑上的文件换没换（传素材的字节数就行）。
    /// 时间轴滚走了就 `cancel`：请求马上断开，返回 nil。片尾以后没有画面的也返回 nil
    pub async fn remote_frame(&self, device: String, id: i64, version: u64, tier_ms: u64, index: u64, cancel: Option<Arc<CancelToken>>) -> Result<Option<String>, MobileError> {
        let path = self.frame_path(&device, id, version, tier_ms, index);
        if path.is_file() {
            return Ok(Some(path.display().to_string()));
        }
        self.need(&device, cap::TIMELINE).await?;
        let token = cancel.map(|c| c.token.clone()).unwrap_or_default();
        if token.is_cancelled() {
            return Ok(None);
        }
        let r = self
            .call(&device, move |c| async move {
                let bytes = tokio::select! {
                    biased;
                    _ = token.cancelled() => return Ok(None),
                    r = c.frame(id, tier_ms, index) => r?,
                };
                if let Some(d) = path.parent() {
                    tokio::fs::create_dir_all(d).await?;
                }
                // 先写到旁边再改名：写到一半 App 被结束不会留下半张图
                let tmp = path.with_extension("part");
                tokio::fs::write(&tmp, &bytes).await?;
                tokio::fs::rename(&tmp, &path).await?;
                Ok(Some(path.display().to_string()))
            })
            .await;
        match r {
            Ok(p) => Ok(p),
            Err(e) if convert::code_of(&e) == code::NOT_FOUND => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// 波形：`count` 个 0–1 的峰值（0 = 默认 150）。带 `from` / `to` 是时间轴要的那一段，高低按整条的最大值算
    pub async fn remote_waveform(&self, device: String, id: i64, count: u32, from: Option<f64>, to: Option<f64>) -> Result<Vec<f32>, MobileError> {
        self.need(&device, cap::TIMELINE).await?;
        self.call(&device, move |c| async move { c.waveform(id, (count > 0).then_some(count as usize), from, to).await }).await
    }

    // ------------------------------------------------------------------ 按方案导出

    /// 按存在电脑上的剪辑方案导出（先 `remote_edl_set`）。马上返回这次导出的任务，在电脑上接着做；进度看 `RemoteEditListener.on_export`，
    /// 做完结果留在电脑的素材库里。`lossless`：无损（每段从最近的关键帧开始）还是精确（重新编码）；`join`：拼成一条还是各自导出；
    /// `only`：只导出这一段（段的 id）。还没标段这类一开始就做不了的直接报错
    pub async fn remote_export(&self, device: String, id: i64, lossless: bool, join: bool, only: Option<u32>) -> Result<RemoteExport, MobileError> {
        self.need(&device, cap::EXPORT).await?;
        let req = ExportReq { id, lossless, join, only };
        let v = self.call(&device, move |c| async move { c.export(&req).await }).await?;
        let e = export(&device, &v).ok_or_else(|| convert::coded(code::FAILED, tr!("和电脑通信出错了")))?;
        if let Some(c) = self.state.lock().unwrap().find_mut(&device) {
            // 实时事件可能先到（带着更新的进度）：有了就不盖
            c.exports.entry(e.id).or_insert(v);
        }
        Ok(e)
    }

    /// 这台电脑上手机发起的导出（最近一次收到的，新的在前）。不联网
    pub fn remote_exports(&self, device: String) -> Vec<RemoteExport> {
        let st = self.state.lock().unwrap();
        st.find(&device).map(|c| c.exports.values().rev().filter_map(|v| export(&device, v)).collect()).unwrap_or_default()
    }

    /// 取消一次导出：电脑上写到一半的文件会删掉。已经结束的返回 false
    pub async fn remote_export_cancel(&self, device: String, task: u64) -> Result<bool, MobileError> {
        self.need(&device, cap::EXPORT).await?;
        self.call(&device, move |c| async move { c.export_cancel(task).await }).await
    }

    // ------------------------------------------------------------------ 边下边播

    /// 系统播放器能不能放电脑上的这条素材（电脑用 ffprobe 看封装和编码，不看扩展名）。
    /// 旧的电脑端问不了：回 `too_old`，App 按「直接能放」试（MP4 / MOV 的多半行）
    pub async fn remote_playable(&self, device: String, id: i64) -> Result<Playability, MobileError> {
        self.need(&device, cap::PLAYABLE).await?;
        let v = self.call(&device, move |c| async move { c.playable(id).await }).await?;
        let s = |k: &str| v[k].as_str().filter(|x| !x.is_empty()).map(str::to_string);
        Ok(Playability {
            mode: match v["play"].as_str() {
                Some("direct") => PlayMode::Direct,
                Some("remux") => PlayMode::Remux,
                _ => PlayMode::No,
            },
            reason: s("reason"),
            container: s("container").unwrap_or_default(),
            video: s("video"),
            audio: s("audio"),
            bytes: v["bytes"].as_u64().unwrap_or(0),
        })
    }

    /// 让电脑准备换好封装的那一份（照搬不编码，一般几秒）。没好时 `ready` 是 false、带进度，隔半秒再问
    pub async fn remote_prepare(&self, device: String, id: i64) -> Result<PrepareProgress, MobileError> {
        self.need(&device, cap::PLAYABLE).await?;
        let v = self.call(&device, move |c| async move { c.prepare(id).await }).await?;
        Ok(PrepareProgress { ready: v["state"] == "ready", percent: v["pct"].as_f64().unwrap_or(0.0), bytes: v["bytes"].as_u64() })
    }

    /// 取素材文件的一段：从 `start` 起最多 `length` 字节（到文件末尾为止）。`remuxed` 取的是换好封装的那一份。
    /// 系统播放器经它边下边播（iOS 的 `AVAssetResourceLoader`）：令牌和钉证书都在 Rust 这头，地址不交给播放器。
    /// 取原文件这一条 0.5.0 的电脑端也有，不看能力
    pub async fn remote_media_range(&self, device: String, id: i64, remuxed: bool, start: u64, length: u32) -> Result<MediaChunk, MobileError> {
        if remuxed {
            self.need(&device, cap::PLAYABLE).await?;
        }
        let end = start.saturating_add(length.max(1) as u64 - 1);
        let (data, total) = self.call(&device, move |c| async move { if remuxed { c.stream_range(id, start, end).await } else { c.file_range(id, start, end).await } }).await?;
        Ok(MediaChunk { data, total })
    }
}
