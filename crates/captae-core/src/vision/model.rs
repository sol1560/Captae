//! 图文向量模型：SigLIP 2 base（patch16，224），图、文两个塔的 ONNX，用 ONNX Runtime（`ort`）在 CPU 上算。只在开了 `vision` 特性时编。
//! 精度按平台选（[`super::Precision`]）：macOS 是 int8 的，Linux、Windows 是 fp16 的；这里不关心是哪种，给什么文件就加载什么。
//!
//! 怎么配都出自 `work/1.0/spikes/s2/RESULT.md`（第 2、3、12、13 节），每一条都是量出来的：
//! - **明确要 CPU**（`with_auto_device(PreferCPU)`）：`ort` 这一版建会话时默认「自动选设备 = 最省电」，在 Mac 上会悄悄用默认参数的 CoreML，
//!   图片推理慢一倍、文字塔内存 7.6 GB，显式登记 CPU 也盖不过它。不报错不提示。CoreML 本身每帧只要 4 毫秒，但每次加载 20 秒、内存 5–7 GB，不用。
//! - **4 线程**：int8 的图片塔每帧 28 毫秒、内存 195 MB，文字塔每条 14 毫秒（macOS）；fp16 的数见 `docs/DESIGN.md` 6.3。
//! - **关掉 `ort` 的 `tracing` 特性和遥测**（Cargo.toml 里没开 tracing；这里 `with_telemetry(false)`）。
//! - **模型是外部数据格式的**（[`super::external`]）：文字塔内存 858 → 361 MB。
//! - **图片预处理**：直接拉成 224×224（不保持比例、不裁剪），双线性（`image` 库的 Triangle），`(x / 255 − 0.5) / 0.5`，通道在前。
//! - **分词**：`tokenizers` 加载仓库里的 `tokenizer.json`；分词前自己转小写（这份 `tokenizer.json` 不转，不转的话首字母大写的英文查询前 1 命中率从 90% 掉到 5%）；
//!   截断到 64、补齐到 64（`<pad>`，编号 0）；不传注意力掩码（模型就是连补齐的部分一起看的）。
//!
//! 两个塔各自用到时才加载，闲了一阵放掉（[`Embedder::release_idle`]）：文字塔加分词器 0.6 秒、约 540 MB，建索引时用不着它。

use anyhow::{anyhow, Context, Result};
use ort::session::builder::AutoDevicePolicy;
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 推理用几个线程
pub const THREADS: usize = 4;
/// 文字截断、补齐到多少个词
pub const TOKENS: usize = 64;
/// 图片拉成多大
pub const SIZE: u32 = 224;

/// 模型的三个文件
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Files {
    pub image: PathBuf,
    pub text: PathBuf,
    pub tokenizer: PathBuf,
}

impl Files {
    /// 模型目录里 `p` 这种精度的那三个（文件名和 `manifest.json` 里这种精度的一组一样）
    pub fn in_dir(dir: &Path, p: super::Precision) -> Files {
        Files { image: dir.join(format!("vision_model_{}.onnx", p.name())), text: dir.join(format!("text_model_{}.onnx", p.name())), tokenizer: dir.join("tokenizer.json") }
    }
}

/// 整个进程共用的运行环境（只能建一次）。建不起来的原因记着，之后每次都报同一句
static ENV: OnceLock<std::result::Result<ort::environment::Environment, String>> = OnceLock::new();

fn env(lib_dirs: &[PathBuf]) -> Result<&'static ort::environment::Environment> {
    ENV.get_or_init(|| build_env(lib_dirs).map_err(|e| format!("{e:#}"))).as_ref().map_err(|e| anyhow!("{e}"))
}

/// macOS：运行库是静态链接进来的
#[cfg(target_os = "macos")]
fn build_env(_lib_dirs: &[PathBuf]) -> Result<ort::environment::Environment> {
    Ok(ort::init().with_name("captae").with_telemetry(false).build()?)
}

/// 别的系统：运行时加载官方的动态库（在哪找见 [`super::runtime`]）
#[cfg(not(target_os = "macos"))]
fn build_env(lib_dirs: &[PathBuf]) -> Result<ort::environment::Environment> {
    let lib = super::runtime::find(lib_dirs).ok_or_else(|| anyhow!(crate::tr!("没有找到 ONNX Runtime 的库，搜画面用不了。重新安装 Captae 可以修好")))?;
    tracing::info!("ONNX Runtime：{}", lib.display());
    let b = ort::init_from(&lib).map_err(|e| {
        let raw = format!("{}：{e}", lib.display());
        tracing::warn!("ONNX Runtime 加载不了：{raw}");
        anyhow!(load_failure(&raw, cfg!(windows) && vc_runtime_missing()))
    })?;
    Ok(b.with_name("captae").with_telemetry(false).build()?)
}

/// 运行库加载不了时给人看的话。Windows 上 onnxruntime.dll 依赖微软的 VC++ 运行库，Windows Server、精简过的系统上常常没有，
/// 加载时只报一句「LoadLibraryExW failed」（2026-12-18 Devin 的 Windows Server 2022 实测）：缺这几个 DLL 时直接说去装运行库、装好重开
/// （运行库在这个进程里只加载一次，装好以后要重新打开 Captae）。语音识别那边同样的情况见 `whisper_setup::whisper_failure`
#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn load_failure(raw: &str, vc_missing: bool) -> String {
    if vc_missing {
        return crate::tr!("这台电脑缺少微软的 Visual C++ 运行库。装上以后重新打开 Captae 再试：{url}", url = crate::whisper_setup::VC_REDIST_URL);
    }
    crate::tr!("ONNX Runtime 的库加载不了：{error}", error = raw)
}

/// Windows：微软 VC++ 运行库（x64）那几个 DLL 在不在系统目录里
#[cfg(not(target_os = "macos"))]
fn vc_runtime_missing() -> bool {
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows")).join("System32");
    ["vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"].iter().any(|n| !sys.join(n).is_file())
}

/// 运行库加载失败的原因（[`load_failure`] 给的那句）；没加载过、加载成功了是 None。
/// 自检「没做成」时据此分清是运行库的事还是模型的事（运行库的事原样显示，不套「模型自检没做成」）
pub fn runtime_error() -> Option<String> {
    ENV.get().and_then(|r| r.as_ref().err().cloned())
}

/// 这台电脑上有没有算向量的运行库：macOS 一直有；别的系统看库文件在不在。
/// 文件在、加载失败（Windows 缺 VC++ 运行库）也算有：设置和素材库照样出「搜画面」，写明为什么用不了（[`super::ModelStatus::unusable`]）。
/// 原来加载失败就算没有，整组藏起来，用的人看不到任何说明（2026-12-18 Devin 的 Windows 实测）
pub fn runtime_available(lib_dirs: &[PathBuf]) -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        if matches!(ENV.get(), Some(Ok(_))) {
            return true;
        }
        super::runtime::find(lib_dirs).is_some()
    }
    #[cfg(target_os = "macos")]
    {
        let _ = lib_dirs;
        true
    }
}

fn session(model: &Path, lib_dirs: &[PathBuf]) -> Result<Session> {
    let e = |x: &dyn std::fmt::Display| anyhow!("{x}");
    let mut b = Session::builder(env(lib_dirs)?)?.with_intra_threads(THREADS).map_err(|x| e(&x))?.with_auto_device(AutoDevicePolicy::PreferCPU).map_err(|x| e(&x))?;
    b.commit_from_file(model).with_context(|| format!("加载模型失败：{}", model.display()))
}

/// 挑输出：名字里带 pooler / embeds 的那个，没有就取第一个
fn pick_output(s: &Session) -> Result<String> {
    let outs = s.outputs();
    outs.iter().find(|o| o.name().contains("pooler") || o.name().contains("embeds")).or(outs.first()).map(|o| o.name().to_string()).ok_or_else(|| anyhow!("模型没有输出"))
}

fn l2(v: &mut [f32]) {
    super::quant::l2(v);
}

/// 预处理：直接拉成 224×224，`(x / 255 − 0.5) / 0.5`，排成通道在前（3 × 224 × 224）
pub fn preprocess(img: &image::RgbImage) -> Vec<f32> {
    let r = image::imageops::resize(img, SIZE, SIZE, image::imageops::FilterType::Triangle);
    let n = (SIZE * SIZE) as usize;
    let mut out = vec![0f32; 3 * n];
    for (i, p) in r.pixels().enumerate() {
        for c in 0..3 {
            out[c * n + i] = p.0[c] as f32 / 255.0 * 2.0 - 1.0;
        }
    }
    out
}

/// 加载分词器，设好截断和补齐
pub fn tokenizer(path: &Path) -> Result<tokenizers::Tokenizer> {
    let mut tok = tokenizers::Tokenizer::from_file(path).map_err(|e| anyhow!("加载分词器失败：{e}"))?;
    // tokenizer.json 里自带「补齐到 64」，没有截断；两样都明确设一遍
    tok.with_truncation(Some(tokenizers::TruncationParams { max_length: TOKENS, ..Default::default() })).map_err(|e| anyhow!("{e}"))?;
    let pad_id = tok.token_to_id("<pad>").unwrap_or(0);
    tok.with_padding(Some(tokenizers::PaddingParams { strategy: tokenizers::PaddingStrategy::Fixed(TOKENS), pad_id, pad_token: "<pad>".into(), ..Default::default() }));
    Ok(tok)
}

/// 分词。`lower`：分词前转小写（正式用一律转；不转只在对照 Python 的输出时用，Python 那边默认不转）
pub fn tokenize(tok: &tokenizers::Tokenizer, text: &str, lower: bool) -> Result<Vec<i64>> {
    let text = if lower { text.to_lowercase() } else { text.to_string() };
    let enc = tok.encode(text, true).map_err(|e| anyhow!("{e}"))?;
    Ok(enc.get_ids().iter().map(|x| *x as i64).collect())
}

struct Side {
    session: Session,
    input: String,
    output: String,
    /// 有的导出还要 attention_mask（SigLIP 训练时不用掩码，全填 1）
    masks: Vec<String>,
}

impl Side {
    fn open(model: &Path, lib_dirs: &[PathBuf]) -> Result<Side> {
        let session = session(model, lib_dirs)?;
        let output = pick_output(&session)?;
        let ins = session.inputs();
        let input = ins.first().map(|i| i.name().to_string()).ok_or_else(|| anyhow!("模型没有输入"))?;
        let masks = ins.iter().skip(1).filter(|i| i.name().contains("mask")).map(|i| i.name().to_string()).collect();
        Ok(Side { session, input, output, masks })
    }
}

/// 算向量的东西。同步的（推理要几十毫秒）：在 `spawn_blocking` 里调
pub struct Embedder {
    files: Files,
    /// 另外去哪找 ONNX Runtime 的动态库（Linux、Windows）
    lib_dirs: Vec<PathBuf>,
    image: Mutex<(Option<Side>, Instant)>,
    text: Mutex<(Option<(Side, tokenizers::Tokenizer)>, Instant)>,
}

impl Embedder {
    pub fn new(files: Files, lib_dirs: Vec<PathBuf>) -> Embedder {
        let now = Instant::now();
        Embedder { files, lib_dirs, image: Mutex::new((None, now)), text: Mutex::new((None, now)) }
    }

    pub fn files(&self) -> &Files {
        &self.files
    }

    /// 用的是哪个 ONNX Runtime：它自己报的那一行（分支名里带版本号、提交号、编译选项）。模型自检的记录带着它，换了就重做。
    /// 会把运行库加载起来（Linux、Windows 上是动态库）
    pub fn runtime(&self) -> Result<String> {
        env(&self.lib_dirs)?;
        Ok(ort::info().trim().to_string())
    }

    /// 一张图（已经解码）的向量：768 维，归一化过
    pub fn image_rgb(&self, img: &image::RgbImage) -> Result<Vec<f32>> {
        let px = preprocess(img);
        let mut g = self.image.lock().unwrap();
        if g.0.is_none() {
            let t = Instant::now();
            g.0 = Some(Side::open(&self.files.image, &self.lib_dirs)?);
            tracing::info!("搜画面：图片塔加载好了，{} 毫秒", t.elapsed().as_millis());
        }
        g.1 = Instant::now();
        let side = g.0.as_mut().unwrap();
        let feed: Vec<(String, ort::value::DynValue)> = vec![(side.input.clone(), Tensor::from_array(([1usize, 3, SIZE as usize, SIZE as usize], px))?.into_dyn())];
        let outs = side.session.run(feed)?;
        let (_, data) = outs[side.output.as_str()].try_extract_tensor::<f32>()?;
        let mut v = data.to_vec();
        l2(&mut v);
        Ok(v)
    }

    /// 一个图片文件（JPEG、PNG）的向量
    pub fn image(&self, path: &Path) -> Result<Vec<f32>> {
        let img = image::open(path).with_context(|| format!("读不了图片 {}", path.display()))?.to_rgb8();
        self.image_rgb(&img)
    }

    /// 一句话的向量（转小写、分词、过文字塔、归一化）。还没减平均向量：那一步在 [`super::search::debias`]
    pub fn text(&self, q: &str) -> Result<Vec<f32>> {
        self.text_with(q, true)
    }

    /// 同上，可以不转小写（只在对照 Python 的输出时用）
    pub fn text_with(&self, q: &str, lower: bool) -> Result<Vec<f32>> {
        let mut g = self.text.lock().unwrap();
        if g.0.is_none() {
            let t = Instant::now();
            let tok = tokenizer(&self.files.tokenizer)?;
            let side = Side::open(&self.files.text, &self.lib_dirs)?;
            g.0 = Some((side, tok));
            tracing::info!("搜画面：文字塔和分词器加载好了，{} 毫秒", t.elapsed().as_millis());
        }
        g.1 = Instant::now();
        let (side, tok) = g.0.as_mut().unwrap();
        let ids = tokenize(tok, q, lower)?;
        let n = ids.len();
        let mut feed: Vec<(String, ort::value::DynValue)> = vec![(side.input.clone(), Tensor::from_array(([1usize, n], ids))?.into_dyn())];
        for m in &side.masks {
            feed.push((m.clone(), Tensor::from_array(([1usize, n], vec![1i64; n]))?.into_dyn()));
        }
        let outs = side.session.run(feed)?;
        let (_, data) = outs[side.output.as_str()].try_extract_tensor::<f32>()?;
        let mut v = data.to_vec();
        l2(&mut v);
        Ok(v)
    }

    /// 分词的结果（对照测试用）
    pub fn token_ids(&self, q: &str, lower: bool) -> Result<Vec<i64>> {
        tokenize(&tokenizer(&self.files.tokenizer)?, q, lower)
    }

    /// 放掉闲了 `older` 以上的塔（内存还给系统）；正在用的不等、不放
    pub fn release_idle(&self, older: Duration) {
        if let Ok(mut g) = self.image.try_lock() {
            if g.0.is_some() && g.1.elapsed() >= older {
                g.0 = None;
            }
        }
        if let Ok(mut g) = self.text.try_lock() {
            if g.0.is_some() && g.1.elapsed() >= older {
                g.0 = None;
            }
        }
    }

    /// 放掉图片塔（模型自检算完以后：只查不建索引的进程用不着它，要建索引时再加载只要零点几秒）
    pub fn release_image(&self) {
        self.image.lock().unwrap().0 = None;
    }

    /// 两个塔现在加载着没有（图片塔，文字塔）
    pub fn loaded(&self) -> (bool, bool) {
        (self.image.lock().unwrap().0.is_some(), self.text.lock().unwrap().0.is_some())
    }
}

/// 要真模型的测试：模型在哪。设 `CAPTAE_TEST_VISION_MODELS=<work/1.0/spikes/s2/models>`（S2 已经下好、改存好的那一份），没设就跳过
#[cfg(test)]
pub(crate) mod testkit {
    use super::*;
    use crate::vision::Precision;

    pub const ENV: &str = "CAPTAE_TEST_VISION_MODELS";

    /// 设成 1 时找不到模型算失败，不跳过。验收和真机上用：跳过只打印一行、测试照样算通过，
    /// 2026-12-03 就这样把 Linux 容器里一次「7 条都过」看错了（其实一条都没执行）
    pub const REQUIRE: &str = "CAPTAE_TEST_VISION_REQUIRE";

    /// S2 的模型目录；没有设、或者目录里没有 base-224 那一份（int8 和 fp16 都要）时回 None 并打印一行（设了 [`REQUIRE`] 时直接失败）
    pub fn s2_models(test: &str) -> Option<PathBuf> {
        let set = std::env::var_os(ENV).map(PathBuf::from);
        let need = ["_external/b224/vision_model_int8.onnx", "_external/b224/vision_model_fp16.onnx"];
        let dir = set.clone().filter(|d| need.iter().all(|n| d.join(n).is_file()));
        if dir.is_none() {
            let why = match &set {
                None => format!("没有设 {ENV}（指到 work/1.0/spikes/s2/models）"),
                Some(d) => format!("{ENV} 指的 {} 里没有 {}", d.display(), need.join("、")),
            };
            if std::env::var_os(REQUIRE).is_some_and(|v| v == "1") {
                panic!("{test}：{why}，而 {REQUIRE}=1 要求这条必须真的执行");
            }
            eprintln!("跳过 {test}：{why}，这条测试要真模型");
        }
        dir
    }

    const HUB: &str = "onnx-community__siglip2-base-patch16-224-ONNX";

    /// S2 改存成外部数据的那一份，`p` 这种精度的（各平台正式用的就是这种存法）
    pub fn of(models: &Path, p: Precision) -> Files {
        Files {
            image: models.join(format!("_external/b224/vision_model_{}.onnx", p.name())),
            text: models.join(format!("_external/b224/text_model_{}.onnx", p.name())),
            tokenizer: models.join(HUB).join("tokenizer.json"),
        }
    }

    /// 从 Hugging Face 下来的原样（单文件的模型），`p` 这种精度的
    pub fn single(models: &Path, p: Precision) -> Files {
        let hub = models.join(HUB);
        Files { image: hub.join(format!("onnx/vision_model_{}.onnx", p.name())), text: hub.join(format!("onnx/text_model_{}.onnx", p.name())), tokenizer: hub.join("tokenizer.json") }
    }

    /// int8 的（macOS 正式用的精度）
    pub fn int8(models: &Path) -> Files {
        of(models, Precision::Int8)
    }

    /// fp32 的（核对预处理和分词：和 Python 的 fp32 输出比，余弦要在 0.99 以上；也是模型自检那份参考向量的来历）
    pub fn fp32(models: &Path) -> Files {
        Files { image: models.join(HUB).join("onnx/vision_model.onnx"), text: models.join("_external/b224/text_model.onnx"), tokenizer: models.join(HUB).join("tokenizer.json") }
    }

    /// S2 的数据目录（`spikes/s2/data`）：模型目录旁边
    pub fn s2_data(models: &Path) -> PathBuf {
        models.parent().unwrap().join("data")
    }

    pub fn read_f32(p: &Path, dim: usize) -> Vec<Vec<f32>> {
        let b = std::fs::read(p).unwrap_or_else(|e| panic!("读不了 {}：{e}", p.display()));
        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect::<Vec<_>>().chunks_exact(dim).map(|c| c.to_vec()).collect()
    }

    pub fn write_f32(p: &Path, rows: &[Vec<f32>]) {
        let b: Vec<u8> = rows.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        std::fs::write(p, b).unwrap_or_else(|e| panic!("写不了 {}：{e}", p.display()));
    }

    pub fn lines(p: &Path) -> Vec<String> {
        std::fs::read_to_string(p).unwrap().lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
    }

    /// 这个进程现在占多少内存、最多占过多少（MB）。Linux 读 /proc，macOS 问 ps（只有现在的；最高值在外面用 `/usr/bin/time -l` 看）
    pub fn rss_mb() -> (f64, Option<f64>) {
        if let Ok(s) = std::fs::read_to_string("/proc/self/status") {
            let kb = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|x| x.parse::<f64>().ok());
            return (kb("VmRSS:").unwrap_or(0.0) / 1024.0, kb("VmHWM:").map(|x| x / 1024.0));
        }
        let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().ok();
        (out.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok()).unwrap_or(0.0) / 1024.0, None)
    }
}

/// 要真模型的测试**按精度各有一份**（设 `CAPTAE_TEST_VISION_MODELS`，验收时再设 `CAPTAE_TEST_VISION_REQUIRE=1`）：
///
/// | | 哪里执行 |
/// |---|---|
/// | 分词、fp32 对 Python、fp16 的各条（对 Python、平均向量、改存外部数据） | 所有平台 |
/// | int8 的「和 Python 接近」「平均向量」 | **只在 macOS**：int8 只在 macOS 上算得对（2026-12-03 量的，见 `docs/DESIGN.md` 6.3），别的平台上这两条本来就过不了，不编进去 |
/// | int8 改存外部数据前后一位不差 | 所有平台（算得对不对是另一回事，改存前后要一样） |
///
/// int8 在别的平台上「算不对」这件事本身由模型自检的测试看着（`selfcheck.rs` 的 `int8_fails_the_self_check_off_macos`）。
#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;
    use crate::vision::{quant, search, Precision};

    fn cos(a: &[f32], b: &[f32]) -> f32 {
        quant::dot_f32(a, b)
    }

    /// 运行库加载不了：缺 VC++ 运行库时说去装、带下载地址（不带看不懂的 LoadLibraryExW）；不缺时带上原文（2026-12-18 Devin 的 Windows 实测）
    #[test]
    fn runtime_load_failure_text() {
        let raw = r"C:\Captae\lib\onnxruntime.dll：failed to load from `C:\Captae\lib\onnxruntime.dll`: LoadLibraryExW failed";
        let vc = load_failure(raw, true);
        assert!(vc.contains(crate::whisper_setup::VC_REDIST_URL) && !vc.contains("LoadLibraryExW"), "{vc}");
        assert!(load_failure(raw, false).contains("LoadLibraryExW"));
    }

    /// 分词对着 S2 存下的 Python 输出核对：9 句（中文、英文、带大写、超长、带 emoji 和全角空格）逐个相同。
    /// `ref224.ids.json` 是 Python 不转小写分的（那边默认不转），所以这里也不转；转小写那条规则由下一条测试管
    #[test]
    fn tokenizer_matches_python() {
        let Some(m) = s2_models("tokenizer_matches_python") else { return };
        let data = s2_data(&m);
        let texts = lines(&data.join("check/txts.txt"));
        let want: Vec<Vec<i64>> = serde_json::from_slice(&std::fs::read(data.join("check/ref224.ids.json")).unwrap()).unwrap();
        assert_eq!(texts.len(), 9);
        let tok = tokenizer(&int8(&m).tokenizer).unwrap();
        for (t, w) in texts.iter().zip(&want) {
            let ids = tokenize(&tok, t, false).unwrap();
            assert_eq!(ids.len(), TOKENS, "补齐、截断到 64：{t}");
            assert_eq!(&ids, w, "{t}");
        }
    }

    /// 转小写：大小写不同的同一句话分出来一样；和 Python 里会转小写的那个分词器（NaFlex 仓库的 Siglip2Tokenizer）逐个相同
    #[test]
    fn lowercases_before_tokenizing() {
        let Some(m) = s2_models("lowercases_before_tokenizing") else { return };
        let tok = tokenizer(&int8(&m).tokenizer).unwrap();
        let a = tokenize(&tok, "A Rocket LAUNCH", true).unwrap();
        assert_eq!(a, tokenize(&tok, "a rocket launch", true).unwrap());
        assert_ne!(a, tokenize(&tok, "A Rocket LAUNCH", false).unwrap());
        let data = s2_data(&m);
        let texts = lines(&data.join("check/txts.txt"));
        let want: Vec<Vec<i64>> = serde_json::from_slice(&std::fs::read(data.join("check/refnf256.ids.json")).unwrap()).unwrap();
        for (t, w) in texts.iter().zip(&want) {
            assert_eq!(&tokenize(&tok, t, true).unwrap(), w, "{t}");
        }
    }

    /// 9 句话、4 张图各算一遍，和 Python（PyTorch，fp32）的输出比：回（文字最小余弦，图片最小余弦）
    fn worst_against_python(e: &Embedder, m: &Path) -> (f32, f32) {
        let data = s2_data(m);
        let (mut worst_t, mut worst_i) = (1f32, 1f32);
        for (t, w) in lines(&data.join("check/txts.txt")).iter().zip(&read_f32(&data.join("check/ref224.txt.f32"), 768)) {
            worst_t = worst_t.min(cos(&e.text_with(t, false).unwrap(), w));
        }
        let mut each = vec![];
        for (p, w) in lines(&data.join("check/imgs.txt")).iter().zip(&read_f32(&data.join("check/ref224.img.f32"), 768)) {
            let c = cos(&e.image(Path::new(p)).unwrap(), w);
            each.push(format!("{} {c:.4}", Path::new(p).file_name().unwrap().to_string_lossy()));
            worst_i = worst_i.min(c);
        }
        eprintln!("  各张图和 Python fp32 的余弦：{}", each.join("，"));
        (worst_t, worst_i)
    }

    /// 预处理和整条链路对着 Python（PyTorch，fp32）的输出核对，照 S2 第 3 节的口径：
    /// fp32 的模型，文字向量余弦 1.000、图片向量最小 0.9986（差在缩放算法上），都要在 0.99 以上
    #[test]
    fn fp32_embeddings_match_python() {
        let Some(m) = s2_models("fp32_embeddings_match_python") else { return };
        let (t, i) = worst_against_python(&Embedder::new(fp32(&m), vec![]), &m);
        eprintln!("fp32 和 Python fp32 的最小余弦：文字 {t:.4}，图片 {i:.4}（S2：1.000、0.9986）");
        assert!(t > 0.999, "{t}");
        assert!(i > 0.99, "{i}");
    }

    /// Linux、Windows 正式用的 fp16：和 fp32 是同一个口径（S2 第 3 节：fp16 和 fp32 都在 0.99 以上；2026-12-03 用六张照片量，fp16 对 fp32 的余弦在
    /// macOS 和 x86_64 的 Linux 上是 1.000，Linux arm64 上 0.9996 以上）。所有平台都执行。
    ///
    /// **Linux arm64 上线是 0.97，别处 0.99**（2026-12-03 定的）。官方 ONNX Runtime 1.32.0 在 Linux arm64 上算 fp16 不是每张图都和 fp32 一样：
    /// 这四张里 `sintel_100.jpg` 是 0.9766（另外三张 0.9959–0.9993，同一台机器上 fp32 是 0.9986）；换 60 张照片各三个样子（原样、压暗、低反差）量，
    /// 对同一台机器上的 fp32 最小 0.9727、180 张里 13 张低于 0.99、图文分数最多差 0.027。这和 macOS 上 int8 的样子差不多（同一批图最小 0.9514、图文分数最多差 0.021，
    /// 那条的线也是 0.97），S2 测试集的命中率、两道门、模型自检在上面都正常。x86_64 的 Linux、Windows 真机上同一批 180 张 fp16 和 fp32 一模一样（最小 1.0000），macOS 上也是。
    /// 量的脚本和原始输出在维护者本机的 `work/1.0/p2/merge/int8check/fp16check.py`、`fp16/`、`devin/`，数写在 `docs/DESIGN.md` 6.3。
    /// Linux arm64 只有服务器镜像的 `full` 变体会用到（NAS、树莓派）
    #[test]
    fn fp16_embeddings_match_python() {
        let Some(m) = s2_models("fp16_embeddings_match_python") else { return };
        let e = Embedder::new(of(&m, Precision::Fp16), vec![]);
        let (t, i) = worst_against_python(&e, &m);
        eprintln!("fp16 和 Python fp32 的最小余弦：文字 {t:.4}，图片 {i:.4}");
        assert!(t > 0.999, "{t}");
        let line = if cfg!(all(target_os = "linux", target_arch = "aarch64")) { 0.97 } else { 0.99 };
        assert!(i > line, "fp16 的图片向量和 Python fp32 的最小余弦只有 {i}（这个平台上要 {line} 以上，见这条测试的说明）");
        assert_eq!(e.loaded(), (true, true));
        e.release_idle(Duration::ZERO);
        assert_eq!(e.loaded(), (false, false));
    }

    /// macOS 正式用的 int8：S2 第 3 节量的是文字最小 0.9926、图片 0.981–0.988（base-256 的数；int8 的图片塔本来就到不了 0.99，命中率没受影响）。
    /// 只在 macOS 上有这条：别的平台上 int8 算不对（图片 0.65–0.91），那里不用它
    #[cfg(target_os = "macos")]
    #[test]
    fn int8_embeddings_stay_close_to_python() {
        let Some(m) = s2_models("int8_embeddings_stay_close_to_python") else { return };
        let e = Embedder::new(int8(&m), vec![]);
        let (worst_t, worst_i) = worst_against_python(&e, &m);
        eprintln!("int8 和 Python fp32 的最小余弦：文字 {worst_t:.4}，图片 {worst_i:.4}");
        assert!(worst_t > 0.985, "{worst_t}");
        assert!(worst_i > 0.97, "{worst_i}");
        assert_eq!(e.loaded(), (true, true));
        e.release_idle(Duration::ZERO);
        assert_eq!(e.loaded(), (false, false));
    }

    /// 背景词库过 `e` 的文字塔，中文、英文各取平均（[`search::mean`] 那两个向量就是这么来的）
    fn bank_means(e: &Embedder) -> [(search::Lang, Vec<f32>); 2] {
        let bank: Vec<&str> = include_str!("data/bank.txt").lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(bank.len(), 120, "先 60 条中文、再 60 条英文");
        [(search::Lang::Zh, &bank[..60]), (search::Lang::En, &bank[60..])].map(|(lang, rows)| {
            assert!(rows.iter().all(|r| search::lang_of(r) == lang), "{lang:?}");
            let mut mean = vec![0f32; 768];
            for r in rows {
                for (a, b) in mean.iter_mut().zip(e.text(r).unwrap()) {
                    *a += b / 60.0;
                }
            }
            (lang, mean)
        })
    }

    /// 随应用带的平均向量就是「背景词库过这种精度的文字塔再取平均」：有模型时重算一遍对照。换了型号、精度忘了重算，这条会红
    fn mean_vectors_match(p: Precision, m: &Path) {
        for (lang, mean) in bank_means(&Embedder::new(of(m, p), vec![])) {
            let shipped = search::mean(lang, p);
            let diff = mean.iter().zip(&shipped).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            eprintln!("{p:?} {lang:?} 的平均向量和随应用带的最大差 {diff:.5}");
            assert!(diff < 2e-3, "{p:?} {lang:?} 的平均向量和随应用带的差了 {diff}");
        }
    }

    #[test]
    fn mean_vectors_match_the_bank_fp16() {
        let Some(m) = s2_models("mean_vectors_match_the_bank_fp16") else { return };
        mean_vectors_match(Precision::Fp16, &m);
    }

    /// 只在 macOS 上有这条（别的平台上 int8 的文字塔也偏：对 fp32 的余弦 0.955–0.988）
    #[cfg(target_os = "macos")]
    #[test]
    fn mean_vectors_match_the_bank_int8() {
        let Some(m) = s2_models("mean_vectors_match_the_bank_int8") else { return };
        mean_vectors_match(Precision::Int8, &m);
    }

    /// 重算随应用带的平均向量，写到 `CAPTAE_VISION_WRITE` 指的目录里（`mean_zh_<精度>.f32`、`mean_en_<精度>.f32`，两种精度都写）。平时不执行：
    /// `CAPTAE_TEST_VISION_MODELS=… CAPTAE_VISION_WRITE=<目录> cargo test --release -p captae-core --lib vision::model::tests::write_mean_vectors -- --ignored --nocapture`，
    /// 核对过以后拷进 `src/vision/data/`。fp16 的那两个就是这么来的（2026-12-03，macOS；int8 的沿用 S2 算的，这里重算的和它差 0.0005 以内）
    #[test]
    #[ignore = "生成随应用带的数据，要真模型和 CAPTAE_VISION_WRITE"]
    fn write_mean_vectors() {
        let m = s2_models("write_mean_vectors").expect("要真模型");
        let out = PathBuf::from(std::env::var_os("CAPTAE_VISION_WRITE").expect("设 CAPTAE_VISION_WRITE=<写到哪个目录>"));
        std::fs::create_dir_all(&out).unwrap();
        for p in Precision::ALL {
            for (lang, mean) in bank_means(&Embedder::new(of(&m, p), vec![])) {
                let name = format!("mean_{}_{}.f32", if lang == search::Lang::Zh { "zh" } else { "en" }, p.name());
                let norm = mean.iter().map(|x| x * x).sum::<f32>().sqrt();
                eprintln!("{name}：长度 {norm:.4}");
                write_f32(&out.join(name), &[mean]);
            }
        }
    }

    /// 自己写的「改存外部数据」和原来的单文件模型算出来的一位不差（图、文两个塔都试）
    fn external_conversion_is_lossless(p: Precision, m: &Path) {
        let one = single(m, p);
        let dir = tempfile::tempdir().unwrap();
        let ours = Files::in_dir(dir.path(), p);
        let size = |f: &Path| std::fs::metadata(f).unwrap().len();
        let r = crate::vision::external::convert(&one.image, &ours.image).unwrap();
        eprintln!("{p:?} 图片塔改存：{r:?}");
        assert!(r.tensors > 10 && r.data_bytes > size(&one.image) * 85 / 100, "{r:?}");
        let r = crate::vision::external::convert(&one.text, &ours.text).unwrap();
        eprintln!("{p:?} 文字塔改存：{r:?}");
        assert!(r.tensors > 10 && r.data_bytes > size(&one.text) * 85 / 100 && r.graph_bytes < 20_000_000, "{r:?}");
        let (a, b) = (Embedder::new(one.clone(), vec![]), Embedder::new(Files { tokenizer: one.tokenizer.clone(), ..ours }, vec![]));
        let img = s2_data(m).join("check/bbb_200.jpg");
        assert_eq!(a.image(&img).unwrap(), b.image(&img).unwrap());
        for q in ["有猫的镜头", "a rocket launch"] {
            assert_eq!(a.text(q).unwrap(), b.text(q).unwrap(), "{q}");
        }
    }

    #[test]
    fn external_conversion_keeps_outputs_identical_int8() {
        let Some(m) = s2_models("external_conversion_keeps_outputs_identical_int8") else { return };
        external_conversion_is_lossless(Precision::Int8, &m);
    }

    /// fp16 的模型里权重也是 `raw_data`（半精度浮点的字节），改存的办法一样管用
    #[test]
    fn external_conversion_keeps_outputs_identical_fp16() {
        let Some(m) = s2_models("external_conversion_keeps_outputs_identical_fp16") else { return };
        external_conversion_is_lossless(Precision::Fp16, &m);
    }

    /// 量内存和速度（平时不执行，一次量一种配置：内存的最高值要一个干净的进程）。
    /// `CAPTAE_VISION_BENCH=<精度>,<存法>,<哪个塔>`：精度 int8 / fp16 / fp32；存法 single（Hugging Face 下来的单文件）、ours（用 [`super::super::external`] 改存到
    /// `CAPTAE_VISION_BENCH_DIR`，没有就现改）、s2（S2 用 Python 改存的那一份）；塔 image / text / both。图片塔算 S2 测试集的前 40 帧（含解码、缩放），文字塔算 40 条查询，各取中位数。
    /// `cargo test --release -p captae-core --lib vision::model::tests::bench -- --ignored --nocapture`
    #[test]
    #[ignore = "量内存和速度，要真模型和 CAPTAE_VISION_BENCH"]
    fn bench() {
        let m = s2_models("bench").expect("要真模型");
        let spec = std::env::var("CAPTAE_VISION_BENCH").expect("设 CAPTAE_VISION_BENCH=<精度>,<存法>,<哪个塔>");
        let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
        let [prec, form, tower] = parts[..] else { panic!("CAPTAE_VISION_BENCH={spec}：要三段") };
        let one = match prec {
            "fp32" => Files { text: m.join("onnx-community__siglip2-base-patch16-224-ONNX/onnx/text_model.onnx"), ..fp32(&m) },
            p => single(&m, Precision::parse(p).expect("精度：int8 / fp16 / fp32")),
        };
        let files = match form {
            "single" => one,
            // S2 用 Python 的 onnx 包改存的那一份（对照用：两种改法占的内存该差不多）
            "s2" if prec == "fp32" => fp32(&m),
            "s2" => of(&m, Precision::parse(prec).unwrap()),
            "ours" => {
                let dir = PathBuf::from(std::env::var_os("CAPTAE_VISION_BENCH_DIR").expect("存法是 ours 时设 CAPTAE_VISION_BENCH_DIR")).join(prec);
                std::fs::create_dir_all(&dir).unwrap();
                let to = Files { image: dir.join("vision_model.onnx"), text: dir.join("text_model.onnx"), tokenizer: one.tokenizer.clone() };
                for (src, dst) in [(&one.image, &to.image), (&one.text, &to.text)] {
                    if !dst.is_file() {
                        let r = crate::vision::external::convert(src, dst).unwrap();
                        eprintln!("改存 {}：{r:?}", dst.display());
                    }
                }
                to
            }
            other => panic!("存法 {other}：single / ours / s2"),
        };
        let e = Embedder::new(files, vec![]);
        let (rss0, _) = rss_mb();
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        let mut line = format!("BENCH {prec},{form},{tower}：加载前 {rss0:.0} MB");
        if tower == "image" || tower == "both" {
            let frames = lines(&s2_data(&m).join("frames.txt"));
            let t = Instant::now();
            e.image(Path::new(&frames[0])).unwrap();
            let first = t.elapsed().as_secs_f64();
            let ms: Vec<f64> = frames.iter().take(40).map(|f| {
                let t = Instant::now();
                e.image(Path::new(f)).unwrap();
                t.elapsed().as_secs_f64() * 1000.0
            }).collect();
            line += &format!("；图片塔 第一帧（含加载）{first:.2} 秒，每帧中位 {:.1} 毫秒（含解码、缩放），现在 {:.0} MB", median(ms), rss_mb().0);
        }
        if tower == "text" || tower == "both" {
            let qs = lines(&s2_data(&m).join("queries.txt"));
            let t = Instant::now();
            e.text(&qs[0]).unwrap();
            let first = t.elapsed().as_secs_f64();
            let ms: Vec<f64> = qs.iter().take(40).map(|q| {
                let t = Instant::now();
                e.text(q).unwrap();
                t.elapsed().as_secs_f64() * 1000.0
            }).collect();
            line += &format!("；文字塔 第一条（含加载分词器）{first:.2} 秒，每条中位 {:.1} 毫秒，现在 {:.0} MB", median(ms), rss_mb().0);
        }
        let (now, peak) = rss_mb();
        eprintln!("{line}；结束时 {now:.0} MB{}", peak.map(|p| format!("，最高 {p:.0} MB")).unwrap_or_default());
    }
}
