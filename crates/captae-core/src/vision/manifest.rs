//! 搜画面的模型从哪下、怎么下：一份清单（文件名、大小、SHA-256）+ 逐个文件下载、核对、断点续传、能取消。
//!
//! **地址只写在一处**：编进程序的 `manifest.json`。这一阶段它指向 Hugging Face 上现成的转换版
//! `onnx-community/siglip2-base-patch16-224-ONNX`，钉在提交 `ba1f3b0`（2025-02-21），每个文件的 SHA-256 写死在清单里
//! （本机下到的文件自己算的，和 Hugging Face 接口报的摘要对过）。正式发布时要换成自己从谷歌的权重导出、放自己的下载地址的
//! （现成的转换版仓库页没写许可、没有转换记录，见 `work/1.0/spikes/s2/RESULT.md` 第 1 节），到时候只改 `manifest.json`。
//!
//! **两种精度各一组文件**（`sets`：int8 一组、fp16 一组，分词器两组里都有、是同一个文件），程序按 [`Precision`] 选一组
//! （macOS 用 int8，Linux、Windows 用 fp16，见 [`super::Precision::platform`]）；选出来的那一组就是 [`Manifest`]。
//!
//! 另外可以用环境变量 `CAPTAE_VISION_MANIFEST` 指到另一份清单（本机文件或 http(s) 地址）：测试用本机假服务，以后自己托管也用得上。
//! 它可以和编进程序的一样带几组（`sets`），也可以只有一组（`model` + `files`）。没有现在这种精度的那一组时不用它（平均向量、分数下限都和型号、精度绑定）。
//!
//! 下载走调用方给的 HTTP 客户端（`Core::http()`：跟着 Captae 的代理设置，服务器模式下带内网地址检查）。
//! 下到一半的文件放在 `<模型目录>/dl/<文件名>.part`，再下时带 `Range` 接着下；每个文件下完核对大小和 SHA-256，对不上就删掉报错。
//! 全部核对过以后，标了 `external` 的模型在本机改存成外部数据格式（[`super::external`]），最后写一个 `ready.json`：有它才算模型在。

use super::Precision;
use crate::tr;
use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// 编进程序的清单
const BUILTIN: &str = include_str!("manifest.json");
/// 换一份清单用的环境变量（本机文件或 http(s) 地址）
pub const MANIFEST_ENV: &str = "CAPTAE_VISION_MANIFEST";
/// 一个文件断了以后再试几次（每次都接着上次下到的地方）
const RETRIES: usize = 3;

/// 清单文件的样子：几种精度各一组文件，名字和地址前缀共用
#[derive(Debug, Clone, Deserialize)]
struct Bundle {
    title: String,
    base: String,
    sets: Vec<Set>,
}

#[derive(Debug, Clone, Deserialize)]
struct Set {
    model: String,
    files: Vec<Item>,
}

/// 一种精度的那一组：要下哪些文件
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    /// 型号和精度（[`Precision::model`]）
    pub model: String,
    /// 界面上的名字
    pub title: String,
    /// 文件地址的前缀（`files[].path` 接在它后面；`path` 自己是完整地址时不接）
    pub base: String,
    pub files: Vec<Item>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item {
    /// 存到模型目录里叫什么
    pub name: String,
    /// 相对 `base` 的路径，或者完整的地址
    pub path: String,
    pub bytes: u64,
    /// 小写十六进制
    pub sha256: String,
    /// 下完以后改存成外部数据格式（.onnx 的模型）
    #[serde(default)]
    pub external: bool,
}

impl Manifest {
    /// 编进程序的那一份里，现在这种精度的一组
    pub fn builtin() -> Manifest {
        Self::builtin_for(Precision::current())
    }

    /// 编进程序的那一份里，`p` 这种精度的一组
    pub fn builtin_for(p: Precision) -> Manifest {
        Self::parse(BUILTIN, p).expect("编进程序的模型清单是合法的，两种精度各有一组")
    }

    /// 读一份清单（带几组的、或者只有一组的），取出 `p` 这种精度的那一组并检查。没有这一组、哪一条不对都报错
    pub fn parse(text: &str, p: Precision) -> Result<Manifest> {
        let v: serde_json::Value = serde_json::from_str(text).context("模型清单读不懂")?;
        let m = if v.get("sets").is_some() {
            let b: Bundle = serde_json::from_value(v).context("模型清单读不懂")?;
            let Some(set) = b.sets.into_iter().find(|s| s.model == p.model()) else {
                bail!("模型清单里没有 {} 这一组", p.model());
            };
            Manifest { model: set.model, title: b.title, base: b.base, files: set.files }
        } else {
            serde_json::from_value::<Manifest>(v).context("模型清单读不懂")?
        };
        m.check_for(p)?;
        Ok(m)
    }

    /// 现在该用哪一份：设了 [`MANIFEST_ENV`] 就读它（读不了、型号不对就报错，不悄悄退回编进程序的那份），没设用编进程序的
    pub async fn resolve(http: &reqwest::Client) -> Result<Manifest> {
        let Some(at) = std::env::var(MANIFEST_ENV).ok().filter(|s| !s.trim().is_empty()) else {
            return Ok(Self::builtin());
        };
        let at = at.trim();
        let text = if at.starts_with("http://") || at.starts_with("https://") {
            http.get(at).send().await?.error_for_status()?.text().await?
        } else {
            tokio::fs::read_to_string(at).await.with_context(|| format!("读不了 {at}"))?
        };
        Self::parse(&text, Precision::current())
    }

    /// 清单本身对不对（按现在这种精度）
    pub fn check(&self) -> Result<()> {
        self.check_for(Precision::current())
    }

    /// 清单本身对不对：型号和精度是 `p` 的那个，文件名是普通的名字，校验和是 64 个十六进制字符
    pub fn check_for(&self, p: Precision) -> Result<()> {
        if self.model != p.model() {
            bail!("模型清单里的型号是 {}，这个版本的 Captae 在这台电脑上用的是 {}", self.model, p.model());
        }
        for f in &self.files {
            let plain = !f.name.is_empty() && Path::new(&f.name).components().count() == 1 && matches!(Path::new(&f.name).components().next(), Some(std::path::Component::Normal(_)));
            if !plain || f.bytes == 0 || f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
                bail!("模型清单里 {} 这一条不对", f.name);
            }
        }
        if self.files.is_empty() {
            bail!("模型清单是空的");
        }
        Ok(())
    }

    /// 一共要下多少字节
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    fn url(&self, f: &Item) -> String {
        if f.path.starts_with("http://") || f.path.starts_with("https://") {
            f.path.clone()
        } else {
            format!("{}{}", self.base, f.path)
        }
    }

    /// 模型目录里该有哪些文件（改存以后的：.onnx 的图和旁边的 `_data`）
    pub fn final_files(&self, dir: &Path) -> Vec<PathBuf> {
        let mut v = vec![];
        for f in &self.files {
            v.push(dir.join(&f.name));
            if f.external {
                v.push(dir.join(format!("{}_data", f.name)));
            }
        }
        v
    }
}

/// 下完、核对过、改存好以后写的记号
#[derive(Debug, Serialize, Deserialize)]
struct Ready {
    model: String,
    files: Vec<String>,
    at: i64,
}

const READY: &str = "ready.json";

/// 模型是什么时候放到位的（记号里的时间，毫秒）。模型自检的记录带着它：重新下过就重做
pub fn ready_at(dir: &Path) -> Option<i64> {
    std::fs::read(dir.join(READY)).ok().and_then(|b| serde_json::from_slice::<Ready>(&b).ok()).map(|r| r.at)
}

/// 模型在不在：有记号、型号对、文件都在
pub fn have(dir: &Path, m: &Manifest) -> bool {
    let Some(r) = std::fs::read(dir.join(READY)).ok().and_then(|b| serde_json::from_slice::<Ready>(&b).ok()) else {
        return false;
    };
    r.model == m.model && m.final_files(dir).iter().all(|p| p.is_file())
}

/// 测试用：只写记号（模型文件由测试自己放好）
#[cfg(test)]
pub(crate) fn mark_ready(dir: &Path, m: &Manifest) {
    let ready = Ready { model: m.model.clone(), files: vec![], at: 1_700_000_000_000 };
    std::fs::write(dir.join(READY), serde_json::to_vec(&ready).unwrap()).unwrap();
}

/// 测试用：不下载，直接在 `dir` 里放上清单里该有的文件（空的）和记号，让它「模型在」
#[cfg(test)]
pub(crate) fn fake_ready(dir: &Path, m: &Manifest) {
    std::fs::create_dir_all(dir).unwrap();
    for p in m.final_files(dir) {
        std::fs::write(p, b"").unwrap();
    }
    mark_ready(dir, m);
}

/// 删掉模型（设置里的「删掉模型」）：模型目录里我们放的东西都删，下到一半的也删。
/// 另一种精度留下的（用环境变量换过精度）也一起删，不让它白占几百 MB
pub fn remove(dir: &Path, m: &Manifest) {
    let _ = std::fs::remove_file(dir.join(READY));
    for p in m.final_files(dir).into_iter().chain(Precision::ALL.into_iter().flat_map(|p| Manifest::builtin_for(p).final_files(dir))) {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_dir_all(dir.join("dl"));
}

/// 下载进度：`done` 是已经下到手的字节数（几个文件加在一起），界面读它
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicU64,
}

fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// 文件的 SHA-256。同步的，放在 `spawn_blocking` 里调
fn sha256_of(p: &Path) -> Result<(u64, String)> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let n = std::io::copy(&mut f, &mut h)?;
    Ok((n, hex(&h.finalize())))
}

/// 被取消了
#[derive(Debug, thiserror::Error)]
#[error("cancelled")]
pub struct Cancelled;

/// 下一个文件到 `dl/<名字>`（已经在、校验和对的不重下）。断了接着下，最多再试 [`RETRIES`] 次
async fn fetch(http: &reqwest::Client, url: &str, f: &Item, dl: &Path, base_done: u64, progress: &Progress, cancel: &CancellationToken) -> Result<PathBuf> {
    let (whole, part) = (dl.join(&f.name), dl.join(format!("{}.part", f.name)));
    if whole.is_file() {
        let w = whole.clone();
        let (n, sum) = tokio::task::spawn_blocking(move || sha256_of(&w)).await??;
        if n == f.bytes && sum.eq_ignore_ascii_case(&f.sha256) {
            progress.done.store(base_done + f.bytes, Ordering::Relaxed);
            return Ok(whole);
        }
        let _ = tokio::fs::remove_file(&whole).await;
    }
    let mut tries = 0;
    loop {
        match fetch_once(http, url, f, &part, base_done, progress, cancel).await {
            Ok(()) => break,
            Err(e) if e.is::<Cancelled>() || e.is::<NoRetry>() => return Err(e),
            Err(e) if tries < RETRIES => {
                tries += 1;
                tracing::info!("下载模型 {} 断了（{e:#}），接着下（第 {tries} 次）", f.name);
                tokio::select! {
                    _ = cancel.cancelled() => return Err(Cancelled.into()),
                    _ = tokio::time::sleep(std::time::Duration::from_millis(if cfg!(test) { 20 } else { 1500 * tries as u64 })) => {}
                }
            }
            Err(e) => return Err(e),
        }
    }
    tokio::fs::rename(&part, &whole).await?;
    Ok(whole)
}

/// 重试没有用的错误：大小或校验和对不上、服务器说没有这个文件
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct NoRetry(String);

async fn fetch_once(http: &reqwest::Client, url: &str, f: &Item, part: &Path, base_done: u64, progress: &Progress, cancel: &CancellationToken) -> Result<()> {
    // 已经下到手的那一段：先算进校验和里
    let mut have = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
    if have > f.bytes {
        let _ = tokio::fs::remove_file(part).await;
        have = 0;
    }
    let mut h = Sha256::new();
    if have > 0 {
        let p = part.to_path_buf();
        h = tokio::task::spawn_blocking(move || -> Result<Sha256> {
            let mut h = Sha256::new();
            std::io::copy(&mut std::fs::File::open(&p)?, &mut h)?;
            Ok(h)
        })
        .await??;
    }
    progress.done.store(base_done + have, Ordering::Relaxed);
    if have < f.bytes {
        let mut req = http.get(url);
        if have > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(Cancelled.into()),
            r = req.send() => r?,
        };
        let status = resp.status();
        if !status.is_success() {
            let msg = tr!("下载搜画面的模型失败（HTTP {status}）", status = status.as_u16());
            // 4xx（除了超时、限速）再试也一样
            if status.is_client_error() && !matches!(status.as_u16(), 408 | 429) {
                return Err(NoRetry(msg).into());
            }
            bail!(msg);
        }
        // 要了后半段、回来的却是整个文件（服务器不认 Range）：从头写
        let resumed = have > 0 && status == reqwest::StatusCode::PARTIAL_CONTENT;
        if have > 0 && !resumed {
            have = 0;
            h = Sha256::new();
        }
        let mut file = tokio::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(part).await?;
        let mut body = resp.bytes_stream();
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = file.flush().await;
                    return Err(Cancelled.into());
                }
                c = body.next() => c,
            };
            let Some(chunk) = chunk else { break };
            let chunk = match chunk {
                Ok(c) => c,
                Err(e) => {
                    // 已经收到的留着，下次接着下
                    let _ = file.flush().await;
                    return Err(e.into());
                }
            };
            have += chunk.len() as u64;
            if have > f.bytes {
                drop(file);
                let _ = tokio::fs::remove_file(part).await;
                return Err(NoRetry(tr!("下载的模型文件 {name} 和清单对不上，已经删掉，再下一次", name = f.name)).into());
            }
            h.update(&chunk);
            file.write_all(&chunk).await?;
            progress.done.store(base_done + have, Ordering::Relaxed);
        }
        file.flush().await?;
        if have < f.bytes {
            bail!("连接断了，{} 只下到 {have} / {}", f.name, f.bytes);
        }
    }
    if !hex(&h.finalize()).eq_ignore_ascii_case(&f.sha256) {
        let _ = tokio::fs::remove_file(part).await;
        return Err(NoRetry(tr!("下载的模型文件 {name} 和清单对不上，已经删掉，再下一次", name = f.name)).into());
    }
    Ok(())
}

/// 把清单里的文件下到 `dir`：逐个下、核对，全部对了再改存、放到位、写记号。
/// 取消（`cancel`）时回的错误是 [`Cancelled`]，下到一半的留着，下次接着下
pub async fn download(http: &reqwest::Client, m: &Manifest, dir: &Path, progress: Arc<Progress>, cancel: CancellationToken) -> Result<()> {
    m.check()?;
    let dl = dir.join("dl");
    tokio::fs::create_dir_all(&dl).await?;
    let _ = tokio::fs::remove_file(dir.join(READY)).await;
    let mut got = vec![];
    let mut base = 0u64;
    for f in &m.files {
        let p = fetch(http, &m.url(f), f, &dl, base, &progress, &cancel).await?;
        base += f.bytes;
        got.push(p);
    }
    // 都下齐、都对了：放到位。改存外部数据要读写几百 MB，放到阻塞线程里
    for (f, src) in m.files.iter().zip(got) {
        if cancel.is_cancelled() {
            return Err(Cancelled.into());
        }
        let dst = dir.join(&f.name);
        if f.external {
            let (s, d) = (src.clone(), dst.clone());
            let r = tokio::task::spawn_blocking(move || super::external::convert(&s, &d)).await?.with_context(|| tr!("整理搜画面的模型失败"))?;
            tracing::info!("模型 {} 改存成外部数据：搬出 {} 个张量，数据 {} MB，图 {} KB", f.name, r.tensors, r.data_bytes / 1_000_000, r.graph_bytes / 1000);
            let _ = tokio::fs::remove_file(&src).await;
        } else {
            tokio::fs::rename(&src, &dst).await?;
        }
    }
    let ready = Ready { model: m.model.clone(), files: m.final_files(dir).iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect(), at: crate::util::now_ms() };
    tokio::fs::write(dir.join(READY), serde_json::to_vec_pretty(&ready)?).await?;
    let _ = tokio::fs::remove_dir_all(&dl).await;
    if !have(dir, m) {
        return Err(anyhow!(tr!("整理搜画面的模型失败")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// 本机假服务：按路径给文件，认 Range；可以让某个文件第一次只给一半就断、可以不认 Range、可以给错的内容。每次请求记一笔
    #[derive(Default)]
    struct Fake {
        files: HashMap<String, Vec<u8>>,
        /// 这个路径的头一次请求只发前 N 个字节，然后断开
        cut_first: Mutex<HashMap<String, usize>>,
        ignore_range: bool,
        /// 每发一块等多久（测取消用）
        slow_ms: u64,
        log: Mutex<Vec<(String, Option<String>)>>,
    }

    async fn serve(State(s): State<Arc<Fake>>, uri: axum::http::Uri, headers: HeaderMap) -> axum::response::Response {
        let path = uri.path().trim_start_matches('/').to_string();
        let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_string);
        s.log.lock().unwrap().push((path.clone(), range.clone()));
        let Some(body) = s.files.get(&path).cloned() else { return StatusCode::NOT_FOUND.into_response() };
        let total = body.len();
        let start = range.as_deref().filter(|_| !s.ignore_range).and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.trim_end_matches('-').parse::<usize>().ok());
        let (status, from) = match start {
            Some(n) if n <= total => (StatusCode::PARTIAL_CONTENT, n),
            _ => (StatusCode::OK, 0),
        };
        let cut = s.cut_first.lock().unwrap().remove(&path);
        let slice = body[from..].to_vec();
        let slow = s.slow_ms;
        // 分小块发：断线、取消都能落在文件中间
        let stream = futures_util::stream::unfold((slice, 0usize, cut), move |(data, sent, cut)| async move {
            if sent >= data.len() {
                return None;
            }
            if cut.is_some_and(|c| sent >= c) {
                return Some((Err(std::io::Error::other("cut")), (data, usize::MAX, cut)));
            }
            if slow > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(slow)).await;
            }
            let end = (sent + 4096).min(data.len());
            let chunk = data[sent..end].to_vec();
            Some((Ok::<_, std::io::Error>(chunk), (data, end, cut)))
        });
        let mut resp = axum::body::Body::from_stream(stream).into_response();
        *resp.status_mut() = status;
        if status == StatusCode::PARTIAL_CONTENT {
            resp.headers_mut().insert(header::CONTENT_RANGE, format!("bytes {from}-{}/{total}", total - 1).parse().unwrap());
        }
        resp
    }

    async fn start(fake: Fake) -> (String, Arc<Fake>) {
        let fake = Arc::new(fake);
        let app = axum::Router::new().fallback(serve).with_state(fake.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://{addr}/"), fake)
    }

    fn bytes(seed: u8, n: usize) -> Vec<u8> {
        (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    fn manifest(base: &str, files: &[(&str, &[u8])]) -> Manifest {
        Manifest {
            model: Precision::current().model().into(),
            title: "t".into(),
            base: base.into(),
            files: files.iter().map(|(n, b)| Item { name: n.to_string(), path: format!("repo/{n}"), bytes: b.len() as u64, sha256: hex(&Sha256::digest(b)), external: false }).collect(),
        }
    }

    fn http() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    /// 两种精度各一组，都钉在同一个提交上，各三个文件；程序按平台选一组
    #[test]
    fn builtin_manifest_has_a_pinned_set_for_each_precision() {
        // S2：int8 是图片塔 95 + 文字塔 283 + 分词器 34 = 412 MB；fp16 是 186 + 565 + 34 = 785 MB
        for (p, bytes) in [(Precision::Int8, 412_354_647u64), (Precision::Fp16, 785_264_785)] {
            let m = Manifest::builtin_for(p);
            m.check_for(p).unwrap();
            assert_eq!(m.model, p.model());
            assert!(p.tag().starts_with(p.model()));
            assert_eq!(m.title, "SigLIP 2 base");
            assert!(m.base.contains("/resolve/ba1f3b0843f24bc5417d38e19c37b287d719b2f4/"), "钉在一个提交上，不是 main");
            assert_eq!(m.files.len(), 3);
            assert_eq!(m.bytes(), bytes, "{p:?}");
            assert_eq!(m.files.iter().filter(|f| f.external).count(), 2);
            assert_eq!(m.final_files(Path::new("/m")).len(), 5);
            // 文件名里带着精度：两种精度的模型放在同一个目录里也不会互相盖掉
            assert!(m.files.iter().filter(|f| f.external).all(|f| f.name.ends_with(&format!("_{}.onnx", p.name()))), "{p:?}");
            // 另一种精度的那一组不能当成这一种用
            let other = Precision::ALL.into_iter().find(|o| *o != p).unwrap();
            assert!(m.check_for(other).is_err());
        }
        // 素材库里记的名字两种精度不一样：换了精度，旧的向量不再参与查询、素材重新看
        assert_ne!(Precision::Int8.tag(), Precision::Fp16.tag());
        assert_ne!(Precision::Int8.model(), Precision::Fp16.model());
        // 分词器两组里是同一个文件
        let tok = |p| Manifest::builtin_for(p).files.into_iter().find(|f| f.name == "tokenizer.json").unwrap();
        assert_eq!(tok(Precision::Int8), tok(Precision::Fp16));
        // 现在用的那一组就是现在这种精度的
        assert_eq!(Manifest::builtin(), Manifest::builtin_for(Precision::current()));
    }

    /// 这个平台正式用哪种精度；环境变量里的名字怎么认
    #[test]
    fn precision_follows_the_platform() {
        assert_eq!(Precision::platform(), if cfg!(target_os = "macos") { Precision::Int8 } else { Precision::Fp16 });
        assert_eq!((Precision::parse("int8"), Precision::parse(" FP16 "), Precision::parse("fp32"), Precision::parse("")), (Some(Precision::Int8), Some(Precision::Fp16), None, None));
    }

    /// 另给的清单：带几组的取现在这种精度的一组；只有一组的要正好是这种精度；没有这一组就拒绝
    #[test]
    fn a_manifest_from_elsewhere_must_have_the_set_for_this_precision() {
        for p in Precision::ALL {
            let other = Precision::ALL.into_iter().find(|o| *o != p).unwrap();
            assert_eq!(Manifest::parse(BUILTIN, p).unwrap().model, p.model());
            let single = serde_json::to_string(&Manifest::builtin_for(p)).unwrap();
            assert_eq!(Manifest::parse(&single, p).unwrap(), Manifest::builtin_for(p));
            assert!(Manifest::parse(&single, other).unwrap_err().to_string().contains(p.model()));
            let only_other = format!(r#"{{"title":"t","base":"http://x/","sets":[{{"model":"{}","files":[]}}]}}"#, other.model());
            assert!(Manifest::parse(&only_other, p).unwrap_err().to_string().contains(p.model()));
        }
        assert!(Manifest::parse("{", Precision::Int8).is_err());
    }

    #[test]
    fn bad_manifests_are_refused() {
        let mut m = Manifest::builtin();
        m.model = "siglip2-so400m/int8".into();
        assert!(m.check().is_err());
        for bad in ["../x", "a/b", "", ".."] {
            let mut m = Manifest::builtin();
            m.files[0].name = bad.into();
            assert!(m.check().is_err(), "{bad}");
        }
        let mut m = Manifest::builtin();
        m.files[0].sha256 = "abc".into();
        assert!(m.check().is_err());
    }

    #[tokio::test]
    async fn downloads_verifies_and_marks_ready() {
        let (a, b) = (bytes(1, 50_000), bytes(2, 9_000));
        let (base, fake) = start(Fake { files: [("repo/a.bin".to_string(), a.clone()), ("repo/b.json".to_string(), b.clone())].into(), ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a), ("b.json", &b)]);
        let dir = tempfile::tempdir().unwrap();
        assert!(!have(dir.path(), &m));
        let p = Arc::new(Progress::default());
        download(&http(), &m, dir.path(), p.clone(), CancellationToken::new()).await.unwrap();
        assert!(have(dir.path(), &m));
        assert!(ready_at(dir.path()).is_some_and(|t| t > 0));
        assert_eq!(p.done.load(Ordering::Relaxed), 59_000);
        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), a);
        assert_eq!(std::fs::read(dir.path().join("b.json")).unwrap(), b);
        assert!(!dir.path().join("dl").exists());
        assert_eq!(fake.log.lock().unwrap().len(), 2);
        // 换一个型号的清单：不算在
        let mut other = m.clone();
        other.model = "x".into();
        assert!(!have(dir.path(), &other));
        remove(dir.path(), &m);
        assert!(!have(dir.path(), &m) && !dir.path().join("a.bin").exists());
    }

    #[tokio::test]
    async fn resumes_after_the_connection_drops() {
        let a = bytes(3, 200_000);
        let (base, fake) = start(Fake { files: [("repo/a.bin".to_string(), a.clone())].into(), cut_first: Mutex::new([("repo/a.bin".to_string(), 80_000)].into()), ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a)]);
        let dir = tempfile::tempdir().unwrap();
        download(&http(), &m, dir.path(), Arc::new(Progress::default()), CancellationToken::new()).await.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), a);
        let log = fake.log.lock().unwrap().clone();
        assert_eq!(log.len(), 2, "{log:?}");
        assert_eq!(log[0].1, None);
        // 第二次带着 Range，从断的地方接着要（不是从头）
        let from: usize = log[1].1.as_deref().unwrap().strip_prefix("bytes=").unwrap().trim_end_matches('-').parse().unwrap();
        assert!(from >= 4096 && from <= 80_000, "{from}");
    }

    #[tokio::test]
    async fn cancel_keeps_the_part_and_the_next_run_continues() {
        let a = bytes(4, 300_000);
        let (base, fake) = start(Fake { files: [("repo/a.bin".to_string(), a.clone())].into(), slow_ms: 5, ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a)]);
        let dir = tempfile::tempdir().unwrap();
        let (p, cancel) = (Arc::new(Progress::default()), CancellationToken::new());
        let job = tokio::spawn({
            let (m, d, p, c) = (m.clone(), dir.path().to_path_buf(), p.clone(), cancel.clone());
            async move { download(&http(), &m, &d, p, c).await }
        });
        while p.done.load(Ordering::Relaxed) < 20_000 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        cancel.cancel();
        let e = job.await.unwrap().unwrap_err();
        assert!(e.is::<Cancelled>(), "{e:#}");
        assert!(!have(dir.path(), &m));
        let part = dir.path().join("dl/a.bin.part");
        let kept = std::fs::metadata(&part).unwrap().len();
        assert!(kept >= 20_000 && kept < 300_000, "{kept}");
        // 再下一次：从留下的地方接着下，进度一开始就不是 0
        let p2 = Arc::new(Progress::default());
        download(&http(), &m, dir.path(), p2.clone(), CancellationToken::new()).await.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), a);
        let log = fake.log.lock().unwrap().clone();
        assert!(log.last().unwrap().1.as_deref().is_some_and(|r| r.starts_with("bytes=") && r != "bytes=0-"), "{log:?}");
    }

    #[tokio::test]
    async fn wrong_content_is_deleted_and_reported() {
        let a = bytes(5, 30_000);
        let mut wrong = a.clone();
        wrong[12_345] ^= 0xff;
        let (base, _) = start(Fake { files: [("repo/a.bin".to_string(), wrong)].into(), ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a)]);
        let dir = tempfile::tempdir().unwrap();
        let e = download(&http(), &m, dir.path(), Arc::new(Progress::default()), CancellationToken::new()).await.unwrap_err();
        assert!(e.to_string().contains("a.bin"), "{e:#}");
        assert!(!have(dir.path(), &m));
        assert!(!dir.path().join("a.bin").exists() && !dir.path().join("dl/a.bin.part").exists());
        // 比清单写的长：也是对不上
        let (base, _) = start(Fake { files: [("repo/a.bin".to_string(), bytes(5, 40_000))].into(), ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a)]);
        assert!(download(&http(), &m, dir.path(), Arc::new(Progress::default()), CancellationToken::new()).await.is_err());
    }

    #[tokio::test]
    async fn a_server_without_range_support_starts_over() {
        let a = bytes(6, 100_000);
        let (base, _) = start(Fake { files: [("repo/a.bin".to_string(), a.clone())].into(), ignore_range: true, ..Default::default() }).await;
        let m = manifest(&base, &[("a.bin", &a)]);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("dl")).unwrap();
        // 留着一段上次下的（内容还是错的）：服务器回整个文件，从头写，结果是对的
        std::fs::write(dir.path().join("dl/a.bin.part"), vec![9u8; 10_000]).unwrap();
        download(&http(), &m, dir.path(), Arc::new(Progress::default()), CancellationToken::new()).await.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a.bin")).unwrap(), a);
    }

    #[tokio::test]
    async fn missing_file_reports_the_status() {
        let (base, _) = start(Fake::default()).await;
        let a = bytes(7, 10);
        let m = manifest(&base, &[("a.bin", &a)]);
        let dir = tempfile::tempdir().unwrap();
        let e = download(&http(), &m, dir.path(), Arc::new(Progress::default()), CancellationToken::new()).await.unwrap_err();
        assert!(e.to_string().contains("404"), "{e:#}");
    }
}
