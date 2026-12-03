//! 图文向量模型：SigLIP 2 base（patch16，224），图、文两个塔都是 int8 的 ONNX，用 ONNX Runtime（`ort`）在 CPU 上算。只在开了 `vision` 特性时编。
//!
//! 怎么配都出自 `work/1.0/spikes/s2/RESULT.md`（第 2、3、12、13 节），每一条都是量出来的：
//! - **明确要 CPU**（`with_auto_device(PreferCPU)`）：`ort` 这一版建会话时默认「自动选设备 = 最省电」，在 Mac 上会悄悄用默认参数的 CoreML，
//!   图片推理慢一倍、文字塔内存 7.6 GB，显式登记 CPU 也盖不过它。不报错不提示。CoreML 本身每帧只要 4 毫秒，但每次加载 20 秒、内存 5–7 GB，不用。
//! - **4 线程**：图片塔每帧 28 毫秒、内存 195 MB；文字塔每条 14 毫秒。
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
    /// 模型目录里的那三个（文件名和 `manifest.json` 里的一样）
    pub fn in_dir(dir: &Path) -> Files {
        Files { image: dir.join("vision_model_int8.onnx"), text: dir.join("text_model_int8.onnx"), tokenizer: dir.join("tokenizer.json") }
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
    let b = ort::init_from(&lib).map_err(|e| anyhow!("{}：{e}", lib.display()))?;
    Ok(b.with_name("captae").with_telemetry(false).build()?)
}

/// 这台电脑上能不能算向量：macOS 一直能；别的系统要找得到运行库
pub fn runtime_available(lib_dirs: &[PathBuf]) -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(r) = ENV.get() {
            return r.is_ok();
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

    /// 两个塔现在加载着没有（图片塔，文字塔）
    pub fn loaded(&self) -> (bool, bool) {
        (self.image.lock().unwrap().0.is_some(), self.text.lock().unwrap().0.is_some())
    }
}

/// 要真模型的测试：模型在哪。设 `CAPTAE_TEST_VISION_MODELS=<work/1.0/spikes/s2/models>`（S2 已经下好、改存好的那一份），没设就跳过
#[cfg(test)]
pub(crate) mod testkit {
    use super::*;

    pub const ENV: &str = "CAPTAE_TEST_VISION_MODELS";

    /// 设成 1 时找不到模型算失败，不跳过。验收和真机上用：跳过只打印一行、测试照样算通过，
    /// 2026-12-03 就这样把 Linux 容器里一次「7 条都过」看错了（其实一条都没执行）
    pub const REQUIRE: &str = "CAPTAE_TEST_VISION_REQUIRE";

    /// S2 的模型目录；没有设、或者目录里没有 base-224 那一份时回 None 并打印一行（设了 [`REQUIRE`] 时直接失败）
    pub fn s2_models(test: &str) -> Option<PathBuf> {
        let set = std::env::var_os(ENV).map(PathBuf::from);
        let dir = set.clone().filter(|d| d.join("_external/b224/vision_model_int8.onnx").is_file());
        if dir.is_none() {
            let why = match &set {
                None => format!("没有设 {ENV}（指到 work/1.0/spikes/s2/models）"),
                Some(d) => format!("{ENV} 指的 {} 里没有 _external/b224/vision_model_int8.onnx", d.display()),
            };
            if std::env::var_os(REQUIRE).is_some_and(|v| v == "1") {
                panic!("{test}：{why}，而 {REQUIRE}=1 要求这条必须真的执行");
            }
            eprintln!("跳过 {test}：{why}，这条测试要真模型");
        }
        dir
    }

    /// S2 改存好的 int8 模型（正式用的那一种精度）
    pub fn int8(models: &Path) -> Files {
        Files {
            image: models.join("_external/b224/vision_model_int8.onnx"),
            text: models.join("_external/b224/text_model_int8.onnx"),
            tokenizer: models.join("onnx-community__siglip2-base-patch16-224-ONNX/tokenizer.json"),
        }
    }

    /// fp32 的（只用来核对预处理和分词：和 Python 的 fp32 输出比，余弦要在 0.99 以上）
    pub fn fp32(models: &Path) -> Files {
        Files {
            image: models.join("onnx-community__siglip2-base-patch16-224-ONNX/onnx/vision_model.onnx"),
            text: models.join("_external/b224/text_model.onnx"),
            tokenizer: models.join("onnx-community__siglip2-base-patch16-224-ONNX/tokenizer.json"),
        }
    }

    /// S2 的数据目录（`spikes/s2/data`）：模型目录旁边
    pub fn s2_data(models: &Path) -> PathBuf {
        models.parent().unwrap().join("data")
    }

    pub fn read_f32(p: &Path, dim: usize) -> Vec<Vec<f32>> {
        let b = std::fs::read(p).unwrap_or_else(|e| panic!("读不了 {}：{e}", p.display()));
        b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect::<Vec<_>>().chunks_exact(dim).map(|c| c.to_vec()).collect()
    }

    pub fn lines(p: &Path) -> Vec<String> {
        std::fs::read_to_string(p).unwrap().lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;
    use crate::vision::{quant, search};

    fn cos(a: &[f32], b: &[f32]) -> f32 {
        quant::dot_f32(a, b)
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

    /// 预处理和整条链路对着 Python（PyTorch，fp32）的输出核对，照 S2 第 3 节的口径：
    /// fp32 的模型，文字向量余弦 1.000、图片向量最小 0.9986（差在缩放算法上），都要在 0.99 以上
    #[test]
    fn fp32_embeddings_match_python() {
        let Some(m) = s2_models("fp32_embeddings_match_python") else { return };
        let data = s2_data(&m);
        let e = Embedder::new(fp32(&m), vec![]);
        let want_txt = read_f32(&data.join("check/ref224.txt.f32"), 768);
        for (t, w) in lines(&data.join("check/txts.txt")).iter().zip(&want_txt) {
            let c = cos(&e.text_with(t, false).unwrap(), w);
            assert!(c > 0.999, "文字「{t}」和 Python 的余弦只有 {c}");
        }
        let want_img = read_f32(&data.join("check/ref224.img.f32"), 768);
        let mut worst = 1f32;
        for (p, w) in lines(&data.join("check/imgs.txt")).iter().zip(&want_img) {
            let c = cos(&e.image(Path::new(p)).unwrap(), w);
            worst = worst.min(c);
        }
        eprintln!("fp32 图片向量和 Python 的最小余弦：{worst:.4}（S2：0.9986）");
        assert!(worst > 0.99, "{worst}");
    }

    /// 正式用的 int8：S2 第 3 节量的是文字最小 0.9926、图片 0.981–0.988（base-256 的数；int8 的图片塔本来就到不了 0.99，命中率没受影响）
    #[test]
    fn int8_embeddings_stay_close_to_python() {
        let Some(m) = s2_models("int8_embeddings_stay_close_to_python") else { return };
        let data = s2_data(&m);
        let e = Embedder::new(int8(&m), vec![]);
        let (mut worst_t, mut worst_i) = (1f32, 1f32);
        for (t, w) in lines(&data.join("check/txts.txt")).iter().zip(&read_f32(&data.join("check/ref224.txt.f32"), 768)) {
            worst_t = worst_t.min(cos(&e.text_with(t, false).unwrap(), w));
        }
        for (p, w) in lines(&data.join("check/imgs.txt")).iter().zip(&read_f32(&data.join("check/ref224.img.f32"), 768)) {
            worst_i = worst_i.min(cos(&e.image(Path::new(p)).unwrap(), w));
        }
        eprintln!("int8 和 Python fp32 的最小余弦：文字 {worst_t:.4}，图片 {worst_i:.4}");
        assert!(worst_t > 0.985, "{worst_t}");
        assert!(worst_i > 0.97, "{worst_i}");
        assert_eq!(e.loaded(), (true, true));
        e.release_idle(Duration::ZERO);
        assert_eq!(e.loaded(), (false, false));
    }

    /// 随应用带的两个平均向量就是「背景词库过 int8 文字塔再取平均」：有模型时重算一遍对照。换了型号、精度忘了重算，这条会红
    #[test]
    fn mean_vectors_match_the_bank() {
        let Some(m) = s2_models("mean_vectors_match_the_bank") else { return };
        let e = Embedder::new(int8(&m), vec![]);
        let bank: Vec<&str> = include_str!("data/bank.txt").lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(bank.len(), 120, "先 60 条中文、再 60 条英文");
        for (lang, rows) in [(search::Lang::Zh, &bank[..60]), (search::Lang::En, &bank[60..])] {
            assert!(rows.iter().all(|r| search::lang_of(r) == lang), "{lang:?}");
            let mut mean = vec![0f32; 768];
            for r in rows {
                for (a, b) in mean.iter_mut().zip(e.text(r).unwrap()) {
                    *a += b / 60.0;
                }
            }
            let shipped = search::mean(lang);
            let diff = mean.iter().zip(&shipped).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(diff < 2e-3, "{lang:?} 的平均向量和随应用带的差了 {diff}");
        }
    }

    /// 自己写的「改存外部数据」和原来的单文件模型算出来的一位不差（图、文两个塔都试）
    #[test]
    fn external_conversion_keeps_outputs_identical() {
        let Some(m) = s2_models("external_conversion_keeps_outputs_identical") else { return };
        let hub = m.join("onnx-community__siglip2-base-patch16-224-ONNX");
        let single = Files { image: hub.join("onnx/vision_model_int8.onnx"), text: hub.join("onnx/text_model_int8.onnx"), tokenizer: hub.join("tokenizer.json") };
        let dir = tempfile::tempdir().unwrap();
        let ours = Files::in_dir(dir.path());
        let r = crate::vision::external::convert(&single.image, &ours.image).unwrap();
        assert!(r.tensors > 10 && r.data_bytes > 80_000_000, "{r:?}");
        let r = crate::vision::external::convert(&single.text, &ours.text).unwrap();
        assert!(r.tensors > 10 && r.data_bytes > 250_000_000 && r.graph_bytes < 20_000_000, "{r:?}");
        let (a, b) = (Embedder::new(single.clone(), vec![]), Embedder::new(Files { tokenizer: single.tokenizer.clone(), ..ours }, vec![]));
        let img = s2_data(&m).join("check/bbb_200.jpg");
        assert_eq!(a.image(&img).unwrap(), b.image(&img).unwrap());
        for q in ["有猫的镜头", "a rocket launch"] {
            assert_eq!(a.text(q).unwrap(), b.text(q).unwrap(), "{q}");
        }
    }
}
