//! `POST /upload?name=<文件名>`：把浏览器里的文件传到服务器、放进素材库。请求体就是文件本身（页面用 XMLHttpRequest 发，才有进度）。
//!
//! - 只收视频、声音、图片（按扩展名先挡一道，传完由 ffprobe 再认一次）。
//! - 边收边写进数据目录下的临时位置（`<数据目录>/data/work/upload/<随机>.part`），收完才挪进保存位置、入库。
//! - 上限：单个文件（`CAPTAE_UPLOAD_MAX_MB`，默认 4096）、同时在传的一共（`CAPTAE_UPLOAD_TOTAL_MB`，默认 8192），还要盘上放得下。
//! - 取消、断开、超了上限：半成品删掉（[`Part`] 被丢掉时删，请求不管怎么结束都走到）。
//! - 文件名只取最后一段，路径符号和控制字符清掉；同名的在后面加 (2)、(3)。
//!
//! 成功回 `{path, name, assetId}`；失败回一句话的 JSON 字符串（和命令失败一样）。

use crate::Srv;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use captae_core::tr;
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

/// 正在传的一共占了多少字节
#[derive(Default)]
pub struct Uploads {
    busy: Arc<AtomicU64>,
}

impl Uploads {
    /// 有没有文件正在传上来（「忙不忙」算它）
    pub fn active(&self) -> bool {
        self.busy.load(Ordering::SeqCst) > 0
    }
}

#[derive(Deserialize)]
pub struct UploadQuery {
    name: String,
}

/// 文件名里不留的字符（各系统的路径符号和保留字符）
const BAD: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];

/// 浏览器给的文件名 → 能放心写到盘上的名字：只取最后一段（`a/b\c.mp4` → `c.mp4`），去掉控制字符和路径符号，
/// 开头的点、结尾的点和空格去掉（不留下隐藏文件、`..`），最长 180 个字节（保住扩展名）。什么都不剩时叫 `upload`
pub fn clean_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = last.chars().filter(|c| !c.is_control() && !BAD.contains(c)).collect();
    let s = s.trim().trim_start_matches('.').trim_end_matches(['.', ' ']).trim();
    if s.is_empty() {
        return "upload".into();
    }
    let (stem, ext) = match s.rsplit_once('.') {
        Some((a, b)) if !a.is_empty() && b.len() <= 12 => (a, format!(".{b}")),
        _ => (s, String::new()),
    };
    let mut cut = stem.len().min(180usize.saturating_sub(ext.len()));
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{ext}", &stem[..cut])
}

/// 保存位置里没人用的名字：`a.mp4`、`a (2).mp4`、`a (3).mp4`……
/// 「有人用」连对象存储里的也算（`captae_core::util::taken`）：文件转存以后本地那份删了，盘上看不出这个名字还有素材在用
fn free_name(dir: &Path, name: &str) -> PathBuf {
    use captae_core::util::taken;
    let p = dir.join(name);
    if !taken(&p) {
        return p;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((a, b)) if !a.is_empty() => (a.to_string(), format!(".{b}")),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|p| !taken(p)).expect("总有没人用的名字")
}

/// 收到一半的文件：占着的额度和盘上的半成品。丢掉它（传完挪走以后、出错、请求断了）就把两样都放掉
struct Part {
    path: PathBuf,
    busy: Arc<AtomicU64>,
    held: u64,
    keep: bool,
}

impl Part {
    /// 再占 `n` 个字节的额度；超了总量回 false
    fn hold(&mut self, n: u64, total: u64) -> bool {
        if self.busy.fetch_add(n, Ordering::SeqCst) + n > total {
            self.busy.fetch_sub(n, Ordering::SeqCst);
            return false;
        }
        self.held += n;
        true
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        self.busy.fetch_sub(self.held, Ordering::SeqCst);
        if !self.keep {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn no(status: StatusCode, msg: String) -> Response {
    let mut r = (status, Json(Value::String(msg))).into_response();
    r.headers_mut().insert("x-captae-code", header::HeaderValue::from_static("FAILED"));
    r
}

fn mb(n: u64) -> String {
    let m = n / 1024 / 1024;
    if m >= 1024 && m % 1024 == 0 {
        format!("{} GB", m / 1024)
    } else {
        format!("{m} MB")
    }
}

/// 不收的时候（太大、不是媒体、同时传的太多）：对方多半还在往这边发。不读就回应、关连接的话，对方收到的是「连接断了」，看不到那句说明。
/// 所以先把还在路上的读掉一些（最多 16 MB、2 秒）再回；真的很大的文件读不完，界面在发之前自己先比过大小（`server_status` 的 `uploadMax`）
async fn drain(mut stream: axum::body::BodyDataStream) {
    let mut left: usize = 16 << 20;
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while let Some(Ok(chunk)) = stream.next().await {
            left = left.saturating_sub(chunk.len());
            if left == 0 {
                break;
            }
        }
    })
    .await;
}

pub async fn serve(State(s): State<Srv>, Query(q): Query<UploadQuery>, h: HeaderMap, body: Body) -> Response {
    let mut stream = body.into_data_stream();
    match receive(&s, &q.name, &h, &mut stream).await {
        Ok(r) => r,
        Err(r) => {
            drain(stream).await;
            r
        }
    }
}

/// 收一个文件。`Err` 是不收的回应（调用方先把剩下的请求体读掉一些再回）
async fn receive(s: &Srv, raw_name: &str, h: &HeaderMap, stream: &mut axum::body::BodyDataStream) -> Result<Response, Response> {
    Ok(match receive_inner(s, raw_name, h, stream).await {
        Outcome::Done(r) => r,
        Outcome::Refused(r) => return Err(r),
    })
}

enum Outcome {
    Done(Response),
    Refused(Response),
}

async fn receive_inner(s: &Srv, raw_name: &str, h: &HeaderMap, stream: &mut axum::body::BodyDataStream) -> Outcome {
    use Outcome::Refused as No;
    let q = UploadQuery { name: raw_name.to_string() };
    let cfg = &s.cfg;
    let name = clean_name(&q.name);
    let ext = name.rsplit_once('.').map(|x| x.1).unwrap_or("");
    let kind = captae_core::detect::media_kind_of_ext(ext);
    if !matches!(kind, "video" | "audio" | "image") {
        return No(no(StatusCode::UNSUPPORTED_MEDIA_TYPE, tr!("只能上传视频、声音和图片")));
    }
    let declared: Option<u64> = h.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let too_big = || no(StatusCode::PAYLOAD_TOO_LARGE, tr!("太大了：单个文件最多 {size}", size = mb(cfg.upload_max)));
    if declared.is_some_and(|n| n > cfg.upload_max) {
        return No(too_big());
    }
    // 盘上要放得下（收的时候占一份，另留 256 MB 给下载和库）
    if let (Some(n), Some((free, _))) = (declared, crate::status::disk(&cfg.home)) {
        if n.saturating_add(256 << 20) > free {
            return No(no(StatusCode::INSUFFICIENT_STORAGE, tr!("服务器上的空间不够放这个文件")));
        }
    }
    let dir = s.core.paths.work.join("upload");
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return No(no(StatusCode::INTERNAL_SERVER_ERROR, tr!("服务器上写不了文件：{err}", err = e)));
    }
    let mut part = Part { path: dir.join(format!("{}.part", hex::encode(rand::random::<[u8; 12]>()))), busy: s.uploads.busy.clone(), held: 0, keep: false };
    let busy_msg = || no(StatusCode::TOO_MANY_REQUESTS, tr!("同时上传的太多了，等前面的传完再传"));
    // 知道大小的一开始就把额度占满；不知道的边收边占
    if let Some(n) = declared {
        if !part.hold(n, cfg.upload_total) {
            return No(busy_msg());
        }
    }
    let mut file = match tokio::fs::File::create(&part.path).await {
        Ok(f) => f,
        Err(e) => return No(no(StatusCode::INTERNAL_SERVER_ERROR, tr!("服务器上写不了文件：{err}", err = e))),
    };
    let mut got = 0u64;
    while let Some(chunk) = stream.next().await {
        // 浏览器那头取消了、网断了：到这里出错，半成品随 part 一起删掉
        let Ok(chunk) = chunk else { return No(no(StatusCode::BAD_REQUEST, tr!("上传中断了"))) };
        got += chunk.len() as u64;
        if got > cfg.upload_max || declared.is_some_and(|n| got > n) {
            return No(too_big());
        }
        if declared.is_none() && !part.hold(chunk.len() as u64, cfg.upload_total) {
            return No(busy_msg());
        }
        if let Err(e) = file.write_all(&chunk).await {
            return No(no(StatusCode::INSUFFICIENT_STORAGE, tr!("服务器上写不了文件：{err}", err = e)));
        }
    }
    if declared.is_some_and(|n| n != got) || got == 0 {
        return No(no(StatusCode::BAD_REQUEST, tr!("上传中断了")));
    }
    if file.flush().await.is_err() || file.sync_all().await.is_err() {
        return No(no(StatusCode::INSUFFICIENT_STORAGE, tr!("服务器上的空间不够放这个文件")));
    }
    drop(file);

    // 收完了：挪进保存位置（按类型分到影片 / 音乐 / 图片），再入库
    let dest_dir = s.core.paths.dir_for_kind(kind).to_path_buf();
    let _ = tokio::fs::create_dir_all(&dest_dir).await;
    let dest = free_name(&dest_dir, &name);
    if tokio::fs::rename(&part.path, &dest).await.is_err() {
        // 临时位置和保存位置不在同一块盘上：拷过去
        if let Err(e) = tokio::fs::copy(&part.path, &dest).await {
            let _ = tokio::fs::remove_file(&dest).await;
            return No(no(StatusCode::INSUFFICIENT_STORAGE, tr!("服务器上写不了文件：{err}", err = e)));
        }
    }
    drop(part);
    let report = captae_core::ops::library::import(&s.core, std::slice::from_ref(&dest), |_, _| {}, |_| {}).await;
    let id = report.ok().and_then(|r| r.added.first().or(r.existed.first()).copied());
    let Some(id) = id else {
        // 扩展名像媒体，ffprobe 读不出来：不留在保存位置里
        let _ = tokio::fs::remove_file(&dest).await;
        return No(no(StatusCode::UNSUPPORTED_MEDIA_TYPE, tr!("这个文件读不出来，不是能用的视频、声音或图片")));
    };
    tracing::info!("上传了一个文件（{}，{} 字节），素材 {id}", kind, got);
    Outcome::Done(Json(json!({"path": dest.display().to_string(), "name": dest.file_name().and_then(|n| n.to_str()).unwrap_or(""), "assetId": id})).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned() {
        for (raw, want) in [
            ("a.mp4", "a.mp4"),
            ("../../etc/passwd", "passwd"),
            ("..\\..\\windows\\system32\\evil.mp4", "evil.mp4"),
            ("/data/data/library.sqlite", "library.sqlite"),
            (".hidden.mp4", "hidden.mp4"),
            ("..", "upload"),
            ("", "upload"),
            ("a\u{0}b\nc.mp4", "abc.mp4"),
            ("we:ird*na?me\"<>|.mov", "weirdname.mov"),
            ("片头 音乐.wav ", "片头 音乐.wav"),
            ("trailing.mp4...", "trailing.mp4"),
        ] {
            assert_eq!(clean_name(raw), want, "{raw:?}");
        }
        let long = format!("{}.mkv", "长".repeat(200));
        let c = clean_name(&long);
        assert!(c.len() <= 180 && c.ends_with(".mkv") && c.starts_with('长'), "{}", c.len());
        assert_eq!(mb(4096 << 20), "4 GB");
        assert_eq!(mb(300 << 20), "300 MB");
    }

    #[test]
    fn same_name_gets_a_number() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(free_name(d.path(), "a.mp4"), d.path().join("a.mp4"));
        std::fs::write(d.path().join("a.mp4"), b"x").unwrap();
        assert_eq!(free_name(d.path(), "a.mp4"), d.path().join("a (2).mp4"));
        std::fs::write(d.path().join("a (2).mp4"), b"x").unwrap();
        assert_eq!(free_name(d.path(), "a.mp4"), d.path().join("a (3).mp4"));
    }
}
