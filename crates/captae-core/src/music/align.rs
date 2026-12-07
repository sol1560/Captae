//! 在本机对歌词时间（计划 M3）：用语音识别（和装了的话「更准的对时间」）把歌词的每行、每个字对到这段音频上。
//!
//! 重活在 `scripts/captae_align.py`（编进程序、运行前写到数据目录，和 `captae_whisper.py` 一样），一步一个进程：
//! - `separate`（「更准的对时间」装了才有）：demucs htdemucs 抽人声，在 `<数据目录>/venv-align` 里跑；
//! - `plan`：faster-whisper 识别（在语音识别的环境里跑）+ 识别出的字和歌词原文做动态规划，求每行的大概时间和逐字时间；
//! - `fa`（「更准的对时间」装了才有）：Qwen3-ForcedAligner-0.6B 每行在窗口里精确对齐。
//!
//! 这里管：要不要跑哪一步、拼出最后的歌词（[`run`]），没有 Shazam 时拿识别结果核对外面的时间（[`verify`]），两个组件的状态，
//! 「更准的对时间」的安装和删除（[`install`]、[`remove`]）。做法和为什么见 `docs/DESIGN.md` 6.4「本机对歌词时间」，
//! 参数是 S3 在 25 首歌上量出来的（维护者本机 `work/apple-music/spikes/s3/RESULT.md`）。

use super::lyrics::{Lyrics, Syl};
use crate::tasks::Scratch;
use crate::tools::Tool;
use crate::whisper_setup::{self as ws, Eta, PipError};
use crate::{tr, Core};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, BufReader};

/// 对时间的脚本，运行前写到 `<数据目录>/captae_align.py`
pub const SCRIPT: &str = include_str!("../../../../scripts/captae_align.py");

/// 「更准的对时间」两个模型在 `<数据目录>/models` 里的目录（Hugging Face 的缓存格式）
const MODEL_DIRS: [&str; 2] = ["models--adefossez--HTDemucs", "models--Qwen--Qwen3-ForcedAligner-0.6B"];
/// 装好以后两个模型里一定有的文件（`snapshots/<版本>/` 下）
const MODEL_FILES: [&str; 2] = ["955717e8.safetensors", "model.safetensors"];

/// 「更准的对时间」装哪些包。都 `--only-binary :all:`、`--no-cache-dir`（删组件时不在 pip 的缓存里留几百 MB）。
/// demucs、qwen-asr 用 `--no-deps` 另装：qwen-asr 照它写的依赖会拉进 gradio、flask、pandas、librosa（连带 numba、llvmlite、scikit-learn）、
/// nagisa 这些对齐用不上的（演示界面、读文件、日韩分词；我们自己切字、交 16 kHz 的数组，日文按字交给它比 nagisa 分词还准一点，M3 实测），
/// demucs 写的 lameenc、sphn 是存 mp3、读文件用的。torchaudio 也用不上（demucs 4.1 只在训练时要）。
/// transformers 照 qwen-asr 0.0.6 写死的版本；huggingface-hub 跟着 transformers 4.57 要 1.0 以下
const PIP_DEPS: &[&str] = &["torch", "numpy", "transformers==4.57.6", "huggingface-hub<1.0", "einops", "julius", "pyyaml", "safetensors", "tqdm"];
const PIP_NODEPS: &[&str] = &["demucs==4.1.0", "qwen-asr==0.0.6"];
/// pip 的下载量：pip 事先不告诉总量，用它当分母。M3 在 macOS arm64、Python 3.12 上实测 173 MB（S3 照 qwen-asr 写的依赖全装是 324 MB），
/// 装完环境占 0.91 GB（S3 1.48 GB）；加上两个模型，装好一共占 2.83 GB
pub const PIP_EST: f64 = 175e6;
/// 两个模型的下载量：htdemucs 84 MB + Qwen3-ForcedAligner-0.6B 1.84 GB（Hugging Face 上的大小）
pub const MODELS_EST: f64 = 1.924e9;

// ---------------------------------------------------------------- 组件的状态

/// 「更准的对时间」的 Python 环境
pub fn venv(core: &Core) -> PathBuf {
    core.paths.data.join("venv-align")
}

fn venv_python(core: &Core) -> PathBuf {
    let v = venv(core);
    if cfg!(windows) {
        v.join("Scripts").join("python.exe")
    } else {
        v.join("bin").join("python3")
    }
}

/// 装好的记号：装完、两个模型下好、试运行过才写，里面记着占了多少字节
fn mark(core: &Core) -> PathBuf {
    venv(core).join("captae-pack.json")
}

fn models_dir(core: &Core) -> PathBuf {
    core.paths.data.join("models")
}

fn model_ready(dir: &Path, file: &str) -> bool {
    std::fs::read_dir(dir.join("snapshots")).map(|rd| rd.flatten().any(|s| s.path().join(file).exists())).unwrap_or(false)
}

/// 一个组件装没装、多大：没装时是要下载多大，装了是占多大（字节）
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PackStatus {
    pub ok: bool,
    pub bytes: u64,
}

/// 「更准的对时间」装好没有（不起 Python，只看文件：设置页、弹窗每次打开都要问）
pub fn pack_status(core: &Core) -> PackStatus {
    let m = models_dir(core);
    let ok = venv_python(core).exists() && MODEL_DIRS.iter().zip(MODEL_FILES).all(|(d, f)| model_ready(&m.join(d), f));
    let installed = ok.then(|| std::fs::read_to_string(mark(core)).ok()).flatten().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v["bytes"].as_u64());
    match installed {
        Some(b) => PackStatus { ok: true, bytes: b },
        None => PackStatus { ok: false, bytes: (PIP_EST + MODELS_EST) as u64 },
    }
}

/// 语音识别装没装、多大：没装时是按设置里的模型要下载多大，装了是环境加已下好的模型占多大
pub async fn whisper_status(core: &Core) -> PackStatus {
    let ok = available(core).await;
    if ok {
        let m = models_dir(core);
        let models: u64 = core.whisper_models().iter().map(|x| dir_bytes(&m.join(format!("models--Systran--faster-whisper-{x}")))).sum();
        PackStatus { ok, bytes: dir_bytes(&core.whisper_venv()) + models }
    } else {
        PackStatus { ok, bytes: (ws::PIP_EST + ws::model_est(&core.settings().whisper_model)) as u64 }
    }
}

/// 目录占多少字节（链接不算，Hugging Face 的 snapshots 都是指向 blobs 的链接）
pub fn dir_bytes(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    let mut t = 0;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            t += dir_bytes(&e.path());
        } else {
            t += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    t
}

/// 用哪个识别模型：设置里的那个下好了就用它，不然用下好的（small 优先，S3：small 和 medium 准确度差不多、快一倍）
fn asr_model(core: &Core) -> Option<String> {
    let have = core.whisper_models();
    let want = core.settings().whisper_model;
    if have.contains(&want) {
        return Some(want);
    }
    ["small", "medium", "base", "large-v3", "large-v2", "tiny"].iter().find(|m| have.iter().any(|h| h == *m)).map(|m| m.to_string()).or_else(|| have.first().cloned())
}

/// 能不能在本机对时间：语音识别装了（能 import faster_whisper）、有一个下好的识别模型
pub async fn available(core: &Core) -> bool {
    #[cfg(test)]
    if testkit::fake(core).is_some() {
        return true;
    }
    asr_model(core).is_some() && crate::subtitle::whisper_available(&core.toolbox()).await
}

// ---------------------------------------------------------------- 语言

/// 按歌词的字猜唱的是什么语言（识别要指定语言）：有假名是日文，谚文是韩文，汉字比拼音文字的词多是中文；
/// 拼音文字按常见的虚词猜（英、西、法、德、葡、意），猜不出当英文
pub fn guess_lang(l: &Lyrics) -> &'static str {
    let (mut kana, mut hangul, mut han, mut words) = (0usize, 0usize, 0usize, 0usize);
    let mut votes = [0usize; 6];
    const LANGS: [&str; 6] = ["en", "es", "fr", "de", "pt", "it"];
    const STOP: [&[&str]; 6] = [
        &["the", "and", "you", "i", "to", "me", "my", "it", "in", "of", "is", "that", "your", "be", "we", "on", "for", "all", "so", "can", "don't", "i'm", "oh", "what", "with"],
        &["que", "el", "la", "y", "en", "no", "mi", "tu", "te", "un", "una", "por", "lo", "es", "con", "se", "yo", "los", "las", "pero", "como", "más"],
        &["je", "tu", "le", "la", "les", "et", "un", "une", "est", "pas", "que", "qui", "dans", "mon", "ma", "moi", "toi", "nous", "vous", "c'est", "j'ai"],
        &["ich", "du", "und", "die", "der", "das", "nicht", "ist", "ein", "eine", "mich", "mir", "dich", "wir", "es", "zu", "mit", "auf", "sie"],
        &["que", "eu", "não", "o", "a", "você", "meu", "minha", "e", "um", "uma", "com", "se", "me", "te", "é", "do", "da", "pra"],
        &["che", "di", "il", "la", "e", "non", "mi", "ti", "un", "una", "sono", "io", "tu", "per", "con", "ma", "è"],
    ];
    for line in &l.lines {
        for c in line.text.chars() {
            match c as u32 {
                0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F => kana += 1,
                0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => hangul += 1,
                0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF => han += 1,
                _ => {}
            }
        }
        for w in line.text.split(|c: char| !(c.is_alphabetic() || c == '\'' || c == '’')) {
            let w = w.to_lowercase().replace('’', "'");
            if w.is_empty() || !w.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || "áéíóúñüàèìòùâêîôûçãõäöß".contains(c)) {
                continue;
            }
            words += 1;
            for (k, s) in STOP.iter().enumerate() {
                if s.contains(&w.as_str()) {
                    votes[k] += 1;
                }
            }
        }
    }
    if kana > 0 && kana * 10 >= kana + han {
        return "ja";
    }
    if hangul > 0 && hangul >= han {
        return "ko";
    }
    if han > 0 && han >= words {
        return "zh";
    }
    let best = (0..6).max_by_key(|&k| (votes[k], usize::MAX - k)).unwrap_or(0);
    if votes[best] == 0 {
        "en"
    } else {
        LANGS[best]
    }
}

// ---------------------------------------------------------------- 跑脚本

/// 一步用了多久、多少内存（脚本最后报的 stats）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stage {
    pub cmd: String,
    pub seconds: f64,
    /// 进程的内存峰值（字节）
    pub maxrss: Option<u64>,
    /// 用 MPS 时显卡那边分出去的内存（字节）
    pub mps: Option<u64>,
    pub device: Option<String>,
}

/// 这次对时间是怎么做的（日志、测试、验收量数字用）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub lang: String,
    pub model: Option<String>,
    /// 先分离了人声（装了「更准的对时间」）
    pub separated: bool,
    /// 用了精确对齐
    pub fa: bool,
    pub stages: Vec<Stage>,
    /// 要对的行里有逐字时间的、只有逐行时间的
    pub word_lines: usize,
    pub line_only: usize,
    /// 没有 Shazam 时核对外面的时间：外面的时间核对上、照用（平移过）的行，本机重新对的行
    pub verified: Option<[usize; 2]>,
    /// 跑「更准的对时间」出错、退回只用识别时的原因
    pub fallback: Option<String>,
    /// 中文歌、语音识别的环境里没有 zhconv（识别出的繁体字没转简体）
    #[serde(default)]
    pub no_zhconv: bool,
}

/// 脚本回的一行结果（plan、fa 一样）
#[derive(Debug, Clone, Deserialize)]
struct OutLine {
    i: usize,
    start: f64,
    end: f64,
    #[serde(default)]
    ratio: Option<f64>,
    syls: Option<Vec<Syl>>,
}

async fn script_path(core: &Core) -> Result<PathBuf> {
    let p = core.paths.data.join("captae_align.py");
    if tokio::fs::read_to_string(&p).await.ok().as_deref() != Some(SCRIPT) {
        tokio::fs::write(&p, SCRIPT).await?;
    }
    Ok(p)
}

/// 用哪个 Python：`whisper` 语音识别的（设置里的 pythonPath），不然是「更准的对时间」的环境
async fn python_command(core: &Core, whisper: bool) -> Result<tokio::process::Command> {
    #[cfg(test)]
    if let Some(f) = testkit::fake(core) {
        let mut c = tokio::process::Command::new(&f.python);
        crate::tools::python_utf8(&mut c);
        return Ok(c);
    }
    if whisper {
        return core.toolbox().command(Tool::Python);
    }
    let mut c = tokio::process::Command::new(venv_python(core));
    crate::tools::no_window(&mut c);
    crate::tools::python_utf8(&mut c);
    Ok(c)
}

/// 跑脚本的一步，`on(0..1)` 报进度，回 `result` 那一行
async fn stage(core: &Core, whisper: bool, cmd: &str, args: Vec<OsString>, report: &mut Report, mut on: impl FnMut(f64)) -> Result<Value> {
    let script = script_path(core).await?;
    let mut c = python_command(core, whisper).await?;
    c.arg("-u").arg(&script).arg(cmd).args(args);
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    // tools::spawn：取消时（整个 future 被丢掉）Python 和它起的子进程一起结束
    let mut child = crate::tools::spawn(&mut c).context(tr!("启动 Python 失败"))?;
    let errp = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut tail: std::collections::VecDeque<String> = Default::default();
        let mut r = BufReader::new(errp).lines();
        while let Ok(Some(l)) = r.next_line().await {
            if tail.len() >= 40 {
                tail.pop_front();
            }
            tail.push_back(l);
        }
        tail.into_iter().collect::<Vec<_>>().join("\n")
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let (mut result, mut err) = (None, None);
    while let Some(l) = lines.next_line().await? {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        match v["type"].as_str() {
            Some("progress") => on(v["value"].as_f64().unwrap_or(0.0)),
            Some("result") => result = Some(v),
            Some("error") => err = Some(v["message"].as_str().unwrap_or("").to_string()),
            Some("note") => tracing::info!("对歌词时间（{cmd}）：{}", v["message"].as_str().unwrap_or("")),
            Some("stats") => {
                let device = result.as_ref().and_then(|r: &Value| r["device"].as_str().map(str::to_string));
                let s = Stage { cmd: cmd.into(), seconds: v["seconds"].as_f64().unwrap_or(0.0), maxrss: v["maxrss"].as_u64(), mps: v["mpsDriver"].as_u64(), device };
                tracing::info!("对歌词时间 {cmd}：{:.1} 秒，内存峰值 {} MB，显卡 {} MB，设备 {:?}", s.seconds, s.maxrss.unwrap_or(0) / 1_000_000, s.mps.unwrap_or(0) / 1_000_000, s.device);
                report.stages.push(s);
            }
            _ => {}
        }
    }
    let st = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    if let (true, Some(r)) = (st.success(), result) {
        return Ok(r);
    }
    tracing::warn!("对歌词时间 {cmd} 没成（{st}）：{}", stderr.trim());
    let why = err.filter(|e| !e.is_empty()).unwrap_or_else(|| stderr.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.contains("Warning")).unwrap_or("").to_string());
    if why.is_empty() {
        bail!(tr!("对歌词时间没有完成（退出码 {code}）", code = st.code().unwrap_or(-1)));
    }
    bail!(tr!("对歌词时间没有完成：{reason}", reason = why))
}

/// 语音识别的环境里没有 zhconv 就补装（M3 以前装的语音识别没有它，识别出的繁体字转不了简体，中文歌对得差）。
/// 要联网（PyPI，0.2 MB）。装「更准的对时间」、语音识别再下一个模型（`ops::app::install_whisper`）时补；
/// **对中文歌词时间之前也补**（12-07 定的：它是已经装了的语音识别的一部分、只有 0.2 MB，不算「大模型要用户点了才下」那一条；不补的话识别出的繁体字对不上简体歌词）。
/// 只往 Captae 自己建的环境（`<数据目录>/venv`）里装，用户在设置里指了别的 Python 时不动它；装不上只记日志，照样往下对
pub async fn ensure_zhconv(core: &Core) {
    #[cfg(test)]
    if testkit::fake(core).is_some() {
        return;
    }
    let Ok(py) = core.toolbox().path(Tool::Python) else { return };
    if !py.starts_with(core.whisper_venv()) {
        return;
    }
    let mut c = tokio::process::Command::new(&py);
    c.args(["-c", "import zhconv"]).kill_on_drop(true);
    crate::tools::no_window(&mut c);
    if matches!(crate::tools::run_full(c, std::time::Duration::from_secs(30)).await, Ok(r) if r.ok) {
        return;
    }
    let mut c = tokio::process::Command::new(&py);
    c.args(["-m", "pip", "install", "--disable-pip-version-check", "--quiet", "--no-cache-dir", "--only-binary", ":all:", "zhconv"]).kill_on_drop(true);
    crate::tools::no_window(&mut c);
    crate::tools::python_utf8(&mut c);
    match crate::tools::run_full(c, std::time::Duration::from_secs(120)).await {
        Ok(r) if r.ok => tracing::info!("语音识别的环境里补装了 zhconv"),
        Ok(r) => tracing::warn!("补装 zhconv 没成：{}", r.stderr.trim()),
        Err(f) => tracing::warn!("补装 zhconv 没成：{}", f.raw),
    }
}

/// 一次对时间要的中间文件（`work/music-align-…`，做完删）和步骤
struct Session<'a> {
    core: &'a Core,
    work: PathBuf,
    _guard: Scratch,
    audio: PathBuf,
    lang: String,
    pack: bool,
    vocals: Option<PathBuf>,
    mix16: Option<PathBuf>,
    report: Report,
}

/// 进度：这一段占总进度的 [from, from + span)
#[derive(Clone, Copy)]
struct Part {
    from: f64,
    span: f64,
}

impl<'a> Session<'a> {
    fn new(core: &'a Core, audio: &Path, lang: &str) -> Result<Session<'a>> {
        crate::tasks::sweep_scratch(&core.paths.work);
        let work = core.paths.work.join(format!("music-align-{}", crate::util::now_ms()));
        std::fs::create_dir_all(&work)?;
        #[cfg(test)]
        let pack = testkit::fake(core).is_none() && !testkit::no_pack_set(core) && pack_status(core).ok;
        #[cfg(not(test))]
        let pack = pack_status(core).ok;
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut report = Report { lang: lang.into(), model: asr_model(core), ..Default::default() };
        // 测试替身喂现成的识别结果，不要真的模型
        #[cfg(test)]
        if testkit::fake(core).is_some() {
            report.model = Some("fake".into());
        }
        Ok(Session { core, _guard: Scratch::new(&work), work, audio: audio.to_path_buf(), lang: lang.into(), pack, vocals: None, mix16: None, report })
    }

    fn models(&self) -> OsString {
        models_dir(self.core).into_os_string()
    }

    /// 装了「更准的对时间」时先分离人声；出错就退回只用识别（说明记进 report）
    async fn separate(&mut self, on: impl FnMut(f64)) {
        if !self.pack {
            return;
        }
        let mix44 = self.work.join("mix44.wav");
        let vocals = self.work.join("vocals16.wav");
        let r = async {
            let mut c = self.core.toolbox().command(Tool::Ffmpeg)?;
            c.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-i"]).arg(&self.audio).args(["-vn", "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le"]).arg(&mix44);
            crate::tools::run_ok(c).await?;
            let args = vec!["--audio".into(), mix44.clone().into_os_string(), "--out".into(), vocals.clone().into_os_string(), "--models-dir".into(), self.models()];
            stage(self.core, false, "separate", args, &mut self.report, on).await
        }
        .await;
        let _ = std::fs::remove_file(&mix44);
        match r {
            Ok(_) => {
                self.vocals = Some(vocals);
                self.report.separated = true;
            }
            Err(e) => {
                tracing::warn!("人声分离没成，只用语音识别对时间：{e:#}");
                self.report.fallback = Some(format!("{e:#}"));
                self.pack = false;
            }
        }
    }

    /// 给识别用的音频：分离出的人声（有的话，PLAN 2.5），不然是原来的声音转成 16 kHz
    async fn asr_audio(&mut self) -> Result<PathBuf> {
        if let Some(v) = &self.vocals {
            return Ok(v.clone());
        }
        if let Some(m) = &self.mix16 {
            return Ok(m.clone());
        }
        let m = self.work.join("mix16.wav");
        #[cfg(test)]
        if testkit::fake(self.core).is_some() {
            self.mix16 = Some(m.clone());
            return Ok(m);
        }
        crate::ffmpeg::to_wav16k(&self.core.toolbox(), &self.audio, &m).await?;
        self.mix16 = Some(m.clone());
        Ok(m)
    }

    fn write_job(&self, name: &str, job: &Value) -> Result<PathBuf> {
        let p = self.work.join(name);
        std::fs::write(&p, serde_json::to_vec(job)?)?;
        Ok(p)
    }

    /// 识别 + 动态规划（`plan`）。回脚本给的每行结果
    async fn plan(&mut self, job: &Value, part: Part, on: &mut impl FnMut(f64)) -> Result<Vec<OutLine>> {
        // 中文歌：M3 以前装的语音识别没有 zhconv，先补上（[`ensure_zhconv`]，已经有就只是 import 一下）
        if matches!(self.lang.as_str(), "zh" | "yue") {
            ensure_zhconv(self.core).await;
        }
        let jp = self.write_job("job-plan.json", job)?;
        let audio = self.asr_audio().await?;
        let model = self.report.model.clone().ok_or_else(|| anyhow!(tr!("还没有下载识别模型")))?;
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut args: Vec<OsString> = vec!["--job".into(), jp.into_os_string(), "--audio".into(), audio.into_os_string(), "--model".into(), model.into(), "--models-dir".into(), self.models()];
        #[cfg(test)]
        if let Some(f) = testkit::fake(self.core) {
            let wp = self.work.join("words.json");
            std::fs::write(&wp, serde_json::to_vec(&f.words)?)?;
            args.extend(["--words".into(), wp.into_os_string()]);
        }
        let core = self.core;
        let r = stage(core, true, "plan", args, &mut self.report, |x| on(part.from + x * part.span)).await?;
        self.report.model = self.report.model.clone().map(|m| format!("{m}@{}", r["device"].as_str().unwrap_or("?")));
        if r["zhconv"] == false && matches!(self.lang.as_str(), "zh" | "yue") {
            // 上面补装 zhconv 没成（没联网、PyPI 上不去、用户指了别的 Python）
            tracing::warn!("语音识别的环境里没有 zhconv：识别出的繁体字没转成简体，中文歌对得会差一些");
            self.report.no_zhconv = true;
        }
        Ok(serde_json::from_value(r["lines"].clone())?)
    }

    /// 精确对齐（`fa`）。`plan` 给没有时间的行的窗口
    async fn fa(&mut self, job: &Value, plan: Option<&[OutLine]>, part: Part, on: &mut impl FnMut(f64)) -> Result<Vec<OutLine>> {
        let vocals = self.vocals.clone().ok_or_else(|| anyhow!("没有分离出的人声"))?;
        let jp = self.write_job("job-fa.json", job)?;
        let mut args: Vec<OsString> = vec!["--job".into(), jp.into_os_string(), "--audio".into(), vocals.into_os_string(), "--models-dir".into(), self.models()];
        if let Some(p) = plan {
            let pl: Vec<Value> = p.iter().map(|l| json!({"i": l.i, "start": l.start, "end": l.end})).collect();
            let pp = self.write_job("plan.json", &json!({"lines": pl}))?;
            args.extend(["--plan".into(), pp.into_os_string()]);
        }
        let core = self.core;
        let r = stage(core, false, "fa", args, &mut self.report, |x| on(part.from + x * part.span)).await?;
        self.report.fa = true;
        Ok(serde_json::from_value(r["lines"].clone())?)
    }
}

/// 交给脚本的歌词：每行的文字、时间（定了的）、要不要对
fn job(l: &Lyrics, lang: &str, targets: &[bool], keep_times: bool) -> Value {
    let lines: Vec<Value> = l
        .lines
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let (s, e) = if keep_times { (x.start, x.end) } else { (None, None) };
            json!({"text": x.text, "start": s, "end": e, "target": targets[i]})
        })
        .collect();
    json!({"lang": lang, "lines": lines})
}

/// 把脚本给的结果填回歌词：有逐字时间的行用逐字时间；只有窗口的行只给逐行时间（原来有时间就留着原来的）
fn apply(l: &mut Lyrics, results: &[&[OutLine]], targets: &[bool], report: &mut Report) {
    for (i, line) in l.lines.iter_mut().enumerate() {
        if !targets[i] {
            continue;
        }
        // 后面的覆盖前面的：精确对齐的结果比识别的准
        let got = results.iter().rev().find_map(|r| r.iter().find(|x| x.i == i));
        line.bg.clear();
        match got {
            Some(r) if r.syls.as_ref().is_some_and(|s| !s.is_empty()) => {
                let syls = r.syls.clone().unwrap();
                line.start = Some(syls[0].start);
                line.end = Some(syls.last().unwrap().end);
                line.syls = syls;
                report.word_lines += 1;
            }
            Some(r) => {
                if line.start.is_none() {
                    line.start = Some(r.start);
                    line.end = Some(r.end);
                }
                line.syls.clear();
                report.line_only += 1;
            }
            None => line.syls.clear(),
        }
    }
    // 没有一个能对的字的行（只有标点）：夹在前后行之间
    let n = l.lines.len();
    for i in 0..n {
        if l.lines[i].start.is_some() || l.lines[i].text.trim().is_empty() {
            continue;
        }
        let prev = l.lines[..i].iter().rev().find_map(|x| x.end.or(x.start));
        let next = l.lines[i + 1..].iter().find_map(|x| x.start);
        if let Some(s) = prev.or(next) {
            l.lines[i].start = Some(s);
            l.lines[i].end = Some(next.unwrap_or(s + 1.0).max(s));
        }
    }
    l.recompute_timing();
}

/// 对时间（M1 留的接口）：把 `lyrics` 对到 `audio` 上。`only` 给行号时只对这几行，别的行照它们原来的时间（当边界）；
/// 要对的行有开始时间时（外面来的逐行时间）用它当窗口，求逐字时间
pub async fn align(core: &Core, audio: &Path, lyrics: &Lyrics, lang: Option<&str>, only: Option<&[usize]>, on: impl FnMut(f64)) -> Result<Lyrics> {
    Ok(run(core, audio, lyrics, lang, only, on).await?.0)
}

/// 同 [`align`]，另外回这次是怎么做的
pub async fn run(core: &Core, audio: &Path, lyrics: &Lyrics, lang: Option<&str>, only: Option<&[usize]>, mut on: impl FnMut(f64)) -> Result<(Lyrics, Report)> {
    let lang = lang.map(str::to_string).unwrap_or_else(|| guess_lang(lyrics).to_string());
    let n = lyrics.lines.len();
    let targets: Vec<bool> = (0..n).map(|i| only.is_none_or(|o| o.contains(&i)) && !lyrics.lines[i].text.trim().is_empty()).collect();
    let mut s = Session::new(core, audio, &lang)?;
    // 都有开始时间、又装了「更准的对时间」：不用识别，直接精确对齐（S3：只知道每行开始就和知道行结束一样准）
    let untimed = (0..n).any(|i| targets[i] && lyrics.lines[i].start.is_none());
    let j = job(lyrics, &lang, &targets, true);
    // 进度：分离 2 成、识别 5.5 成、精确对齐 2.5 成（没有的那几步不算）
    let (sep, asr, fa) = if s.pack { (0.2, if untimed { 0.55 } else { 0.0 }, 0.25) } else { (0.0, 1.0, 0.0) };
    let total = sep + asr + fa;
    let p_sep = Part { from: 0.0, span: sep / total };
    s.separate(|x| on(p_sep.from + x * p_sep.span)).await;
    // 分离没成（退回只用识别）时，识别占剩下的全部
    let (p_asr, p_fa) = if s.pack { (Part { from: p_sep.span, span: asr / total }, Part { from: (sep + asr) / total, span: fa / total }) } else { (Part { from: p_sep.span, span: 1.0 - p_sep.span }, Part { from: 1.0, span: 0.0 }) };
    let mut plan = None;
    if !s.pack || untimed {
        plan = Some(s.plan(&j, p_asr, &mut on).await?);
    }
    let mut fa_out = None;
    if s.pack {
        match s.fa(&j, plan.as_deref(), p_fa, &mut on).await {
            Ok(r) => fa_out = Some(r),
            Err(e) => {
                tracing::warn!("精确对齐没成，用语音识别的结果：{e:#}");
                s.report.fallback = Some(format!("{e:#}"));
                if plan.is_none() {
                    plan = Some(s.plan(&j, p_fa, &mut on).await?);
                }
            }
        }
    }
    let mut out = lyrics.clone();
    let mut results: Vec<&[OutLine]> = vec![];
    if let Some(p) = &plan {
        results.push(p);
    }
    if let Some(f) = &fa_out {
        results.push(f);
    }
    let mut report = std::mem::take(&mut s.report);
    apply(&mut out, &results, &targets, &mut report);
    #[cfg(test)]
    testkit::record(core, &report, &out);
    on(1.0);
    Ok((out, report))
}

// ---------------------------------------------------------------- 没有 Shazam 时核对外面的时间

/// 一组：这几行外面的时间往后挪 `shift` 秒就对上了这段音频
const VERIFY_TOL: f64 = 0.6;
/// 一组至少几行对得上才信
const VERIFY_MIN: usize = 3;

/// 核对外面的时间（PLAN 2.4「没有 Shazam 时」）：`offs` 是本机对出来的每行偏移（行号, 这段音频里的时间 − 外面的时间，[`line_offset`]），
/// 回每行要平移多少，核对不了的行回 None。`ext` 是外面的每行开始（原曲的时间）。
/// 做法和 Shazam 的那套一样（`offset::map`）：按行的顺序相邻差 0.6 秒以内归一组；夹在同一组中间、不到 3 行的一小撮当识别错了丢掉；
/// 3 行以上的组才信，管它从第一行到最后一行（第一组往前、最后一组往后一直管到头，除非那头有对不上的行）；
/// 两组之间的行不确定（剪辑点在那里）。各组的偏移要让行的顺序不乱（后一组的行在这段音频里不能跑到前一组前面去）
pub fn verify_shifts(ext: &[Option<f64>], offs: &[(usize, f64)]) -> Vec<Option<f64>> {
    let n = ext.len();
    let mut pts: Vec<(usize, f64)> = offs.iter().copied().filter(|&(i, _)| i < n && ext[i].is_some()).collect();
    pts.sort_by_key(|p| p.0);
    let med = |g: &[(usize, f64)]| {
        let mut v: Vec<f64> = g.iter().map(|p| p.1).collect();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let mut groups: Vec<Vec<(usize, f64)>> = vec![];
    for p in pts {
        match groups.last_mut() {
            Some(g) if (med(g) - p.1).abs() <= VERIFY_TOL => g.push(p),
            _ => groups.push(vec![p]),
        }
    }
    // 夹在偏移一样的两组中间的一小撮：识别错了，丢掉，两边合并
    let mut i = 1;
    while i + 1 < groups.len() {
        if groups[i].len() < VERIFY_MIN && (med(&groups[i - 1]) - med(&groups[i + 1])).abs() <= VERIFY_TOL {
            let next = groups.remove(i + 1);
            groups.remove(i);
            groups[i - 1].extend(next);
        } else {
            i += 1;
        }
    }
    let lonely_start = groups.first().is_some_and(|g| g.len() < VERIFY_MIN);
    let lonely_end = groups.last().is_some_and(|g| g.len() < VERIFY_MIN);
    let solid: Vec<(f64, usize, usize)> = groups.iter().filter(|g| g.len() >= VERIFY_MIN).map(|g| (med(g), g[0].0, g[g.len() - 1].0)).collect();
    let mut out = vec![None; n];
    let k = solid.len();
    for (x, &(shift, a, b)) in solid.iter().enumerate() {
        let from = if x == 0 && !lonely_start { 0 } else { a };
        let to = if x + 1 == k && !lonely_end { n - 1 } else { b };
        for o in out.iter_mut().take(to + 1).skip(from) {
            *o = Some(shift);
        }
    }
    // 挪完行的顺序不能乱：有一处乱了就不信这几组（整份都在本机重新对）
    let moved: Vec<f64> = (0..n).filter_map(|i| Some(ext[i]? + out[i]?)).collect();
    if moved.windows(2).any(|w| w[1] + 0.5 < w[0]) {
        return vec![None; n];
    }
    out
}

/// 外面的一行要挪多少才对上本机对出来的 `got`（这段音频里的时间）。外面有真的逐字时间（AMLL）、两边是同一串字时逐个字比，取中位数；
/// 不然比行开始。M3 实测：比行开始偏早约 0.2 秒（识别的第一个词常常早开始），逐个字比只差识别本身的偏差（S3：small 中文约 −0.1 秒，精确对齐 +0.01 秒）
pub fn line_offset(ext: &super::lyrics::Line, got: &[Syl]) -> Option<f64> {
    let first = got.first()?;
    let alnum = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<Vec<char>>();
    if super::lyrics::real_syls(ext) {
        // 外面每个字的开始：一个音节几个字就在音节的时间里平分
        let (mut ec, mut et) = (vec![], vec![]);
        for s in &ext.syls {
            let cs = alnum(&s.text);
            let k = cs.len().max(1) as f64;
            for (j, c) in cs.into_iter().enumerate() {
                ec.push(c);
                et.push(s.start + (s.end - s.start) * j as f64 / k);
            }
        }
        // 本机对出来的每一段：第一个字在这一行的第几个字
        let (mut gc, mut gp) = (vec![], vec![]);
        for s in got {
            let cs = alnum(&s.text);
            if !cs.is_empty() {
                gp.push((gc.len(), s.start));
            }
            gc.extend(cs);
        }
        if !gp.is_empty() && ec == gc {
            let mut d: Vec<f64> = gp.iter().map(|&(p, t)| t - et[p]).collect();
            d.sort_by(f64::total_cmp);
            return Some(d[d.len() / 2]);
        }
    }
    Some(first.start - ext.start?)
}

/// 没有 Shazam 时（按标题找到的、没认出来、关了 Shazam、或者 Shazam 的时间对应画不出来）先用本机识别核对外面的时间：
/// 识别整首、和歌词原文对（装了「更准的对时间」时再每行精确对齐一次），按每行的偏移（[`line_offset`]）分段（[`verify_shifts`]）；
/// 对上的行照外面的时间平移（外面的时间是人校的，比本机对的准），核对不了的行用本机对的。`lyrics` 是原曲的时间。
/// `words`：要对到每个字（用户选了「在本机对时间」）。外面只有逐行时间的行核对上以后，用本机对出来的逐字时间（这一行的开始和平移过的差 1 秒以内才用）
pub async fn verify(core: &Core, audio: &Path, lyrics: &Lyrics, lang: Option<&str>, words: bool, mut on: impl FnMut(f64)) -> Result<(Lyrics, Report)> {
    let lang = lang.map(str::to_string).unwrap_or_else(|| guess_lang(lyrics).to_string());
    let n = lyrics.lines.len();
    let all: Vec<bool> = (0..n).map(|i| !lyrics.lines[i].text.trim().is_empty()).collect();
    let mut s = Session::new(core, audio, &lang)?;
    // 进度：分离 0–0.2，识别到 0.75，精确对齐到 1；没装「更准的对时间」时识别占全部
    let tried = s.pack;
    s.separate(|x| on(x * 0.2)).await;
    let p_asr = match (tried, s.pack) {
        (_, true) => Part { from: 0.2, span: 0.55 },
        (true, false) => Part { from: 0.2, span: 0.8 },
        _ => Part { from: 0.0, span: 1.0 },
    };
    let j = job(lyrics, &lang, &all, false);
    let plan = s.plan(&j, p_asr, &mut on).await?;
    // 装了「更准的对时间」：每行在识别求出的窗口里精确对齐（S3：逐字的偏差比识别小得多），量偏移、重新对的行都用它
    let mut fa = None;
    if s.pack {
        match s.fa(&j, Some(&plan), Part { from: 0.75, span: 0.25 }, &mut on).await {
            Ok(r) => fa = Some(r),
            Err(e) => {
                tracing::warn!("精确对齐没成，用语音识别的结果：{e:#}");
                s.report.fallback = Some(format!("{e:#}"));
            }
        }
    }
    let find = |v: &[OutLine], i: usize| v.iter().find(|x| x.i == i).cloned();
    let best = |i: usize| fa.as_deref().and_then(|f| find(f, i)).or_else(|| find(&plan, i));
    // 量偏移只用识别对得好的行（窗口可信；匹配上六成以上的字）
    let good = |i: usize| plan.iter().any(|p| p.i == i && p.syls.is_some() && p.ratio.unwrap_or(0.0) >= 0.6);
    let offs: Vec<(usize, f64)> = (0..n).filter(|&i| all[i] && good(i)).filter_map(|i| Some((i, line_offset(&lyrics.lines[i], best(i)?.syls.as_deref()?)?))).collect();
    let ext: Vec<Option<f64>> = lyrics.lines.iter().map(|l| l.start).collect();
    let shifts = verify_shifts(&ext, &offs);
    let mut out = lyrics.clone();
    // redo：核对不了，去掉外面的时间、本机重新对；refine：核对上了、外面只有逐行时间、要对到每个字
    let (mut redo, mut refine) = (vec![false; n], vec![false; n]);
    for (i, line) in out.lines.iter_mut().enumerate() {
        if !all[i] {
            continue;
        }
        match (shifts[i], line.start) {
            (Some(d), Some(_)) => {
                super::shift_line(line, d);
                refine[i] = words && !super::lyrics::real_syls(line);
            }
            _ => {
                redo[i] = true;
                line.start = None;
                line.end = None;
                line.syls.clear();
                line.bg.clear();
            }
        }
    }
    let kept = (0..n).filter(|&i| all[i] && !redo[i]).count();
    let redone = redo.iter().filter(|x| **x).count();
    tracing::info!("核对外面的歌词时间：{kept} 行对上了（平移），{redone} 行在本机重新对，{} 行再求逐字时间", refine.iter().filter(|x| **x).count());
    let targets: Vec<bool> = (0..n).map(|i| redo[i] || refine[i]).collect();
    let picked: Vec<OutLine> = (0..n)
        .filter(|&i| targets[i])
        .filter_map(|i| {
            let b = best(i)?;
            if redo[i] {
                return Some(b);
            }
            (b.syls.is_some() && out.lines[i].start.is_some_and(|s0| (b.start - s0).abs() <= 1.0)).then_some(b)
        })
        .collect();
    let mut report = std::mem::take(&mut s.report);
    apply(&mut out, &[&picked], &targets, &mut report);
    report.verified = Some([kept, redone]);
    #[cfg(test)]
    testkit::record(core, &report, &out);
    on(1.0);
    Ok((out, report))
}

// ---------------------------------------------------------------- 安装、删除「更准的对时间」

/// 装「更准的对时间」：建 `<数据目录>/venv-align`、装包、下两个模型、试运行。`on(进度 0–1, 现在在做什么, 估计还要几秒)`。
/// 进度照语音识别那一套（`whisper_setup`）：pip 的字节进度 + 模型的字节进度合成一条，剩余时间按最近 10 秒的速度估
pub async fn install(core: &Core, on: impl Fn(f64, String, Option<u64>)) -> Result<PackStatus> {
    // 用户点了下载：顺带给 M3 以前装的语音识别补上 zhconv
    ensure_zhconv(core).await;
    if pack_status(core).ok {
        on(1.0, tr!("「更准的对时间」可以用了"), Some(0));
        return Ok(pack_status(core));
    }
    let v = venv(core);
    let py = venv_python(core);
    let mut total = PIP_EST + MODELS_EST;
    let mut eta = Eta::new();
    // 上次没装完（没有记号）的环境：接着用，pip 会跳过已经装好的
    if !py.exists() {
        // 这些组件只有 Python 3.10–3.13 有现成的包（demucs 4.1.0 要 3.10 以上，torch 还没有更新版本的）。系统里挑出来的不是这几个版本时一上来就说清楚，
        // 不先下一百多 MB、装完第一批才报（12-07 虚拟机里实测：没装别的 Python 时用的是 macOS 自带的 /usr/bin/python3，3.9）
        if let Some(ver) = ws::system_python_version().await.filter(|v| !ws::PREFERRED.contains(&v.as_str())) {
            bail!(tr!("没有装好「更准的对时间」：这台电脑上的 Python {version} 还没有现成的组件。请装 Python 3.12（python.org），装好后再试", version = ver));
        }
        on(0.0, tr!("准备 Python 环境（1/3）"), None);
        ws::make_venv(&v, "更准的对时间").await?;
    }
    ws::ensure_pip(&v, &py, "更准的对时间").await?;

    on(0.0, tr!("下载组件（2/3）"), None);
    let progress = ws::pip_progress_arg(&py).await;
    let mut got_all = 0.0;
    for (k, (pkgs, nodeps)) in [(PIP_DEPS, false), (PIP_NODEPS, true)].into_iter().enumerate() {
        let mut args = vec!["--only-binary", ":all:", "--no-cache-dir"];
        if nodeps {
            args.push("--no-deps");
        }
        args.extend_from_slice(pkgs);
        let base = got_all;
        let r = ws::pip_install(&py, progress, &args, |got, installing| {
            let got = base + got;
            total = total.max(got + MODELS_EST);
            if installing {
                on((got / total).min(0.99), tr!("安装组件（2/3）"), None);
            } else {
                let left = eta.push(got, PIP_EST.max(got * 1.02));
                on((got / total).min(0.99), tr!("下载组件（2/3）· {done} / 约 {total}", done = ws::mb(got), total = ws::mb(PIP_EST.max(got))), left);
            }
        })
        .await;
        match r {
            Ok(b) => got_all += b,
            Err(PipError::NoWheel(ver)) => {
                let _ = tokio::fs::remove_dir_all(&v).await;
                bail!(tr!("没有装好「更准的对时间」：这台电脑上的 Python {version} 还没有现成的组件。请装 Python 3.12（python.org），装好后再试", version = ver));
            }
            Err(PipError::Other(last)) => bail!(tr!("没有装好「更准的对时间」：{error}", error = last)),
        }
        tracing::info!("「更准的对时间」第 {} 批包装好了，累计下载 {}", k + 1, ws::mb(got_all));
    }

    // 模型（中间安装那一阵没有下载，重新测速）
    let mut eta = Eta::new();
    let pip_bytes = got_all;
    let mut report = Report::default();
    let args: Vec<OsString> = vec!["--models-dir".into(), models_dir(core).into_os_string()];
    let script = script_path(core).await?;
    let mut c = python_command(core, false).await?;
    c.arg("-u").arg(&script).arg("download").args(&args);
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let mut child = crate::tools::spawn(&mut c).context(tr!("启动 Python 失败"))?;
    let errp = child.stderr.take().unwrap();
    let err_task = tokio::spawn(async move {
        let mut s = String::new();
        let mut r = BufReader::new(errp).lines();
        while let Ok(Some(l)) = r.next_line().await {
            s.push_str(&l);
            s.push('\n');
        }
        s
    });
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut failed = None;
    while let Some(l) = lines.next_line().await? {
        let Ok(x) = serde_json::from_str::<Value>(&l) else { continue };
        match x["type"].as_str() {
            Some("download") => {
                let done = x["done"].as_f64().unwrap_or(0.0);
                let mt = x["total"].as_f64().filter(|t| *t >= MODELS_EST * 0.5).unwrap_or(MODELS_EST).max(done);
                let left = eta.push(done, mt);
                on(((pip_bytes + done) / (pip_bytes + mt)).min(0.99), tr!("下载模型（3/3）· {done} / {total}", done = ws::mb(done), total = ws::mb(mt)), left);
            }
            Some("error") => failed = Some(x["message"].as_str().unwrap_or("").to_string()),
            Some("note") => tracing::info!("下载「更准的对时间」的模型：{}", x["message"].as_str().unwrap_or("")),
            _ => {}
        }
    }
    let st = child.wait().await?;
    let stderr = err_task.await.unwrap_or_default();
    if !st.success() || failed.is_some() {
        let msg = failed.unwrap_or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string());
        tracing::warn!("下载「更准的对时间」的模型失败：{msg}\n{}", stderr.trim());
        let low = msg.to_ascii_lowercase();
        if ["connection", "max retries", "resolve", "timed out", "timeout", "network"].iter().any(|k| low.contains(k)) {
            bail!(tr!("下载模型时连不上网络（huggingface.co），可以稍后再试"));
        }
        bail!(tr!("下载模型失败：{error}", error = msg));
    }

    // 试运行：几个组件 import 得了、两个模型读得出来（不在这里查出来的话会说「可以用了」，一用就失败）
    on(0.99, tr!("试运行"), None);
    stage(core, false, "check", args, &mut report, |_| {}).await.map_err(|e| anyhow!(tr!("「更准的对时间」装好了但起不来：{error}", error = format!("{e:#}"))))?;
    let m = models_dir(core);
    let bytes = dir_bytes(&v) + MODEL_DIRS.iter().map(|d| dir_bytes(&m.join(d))).sum::<u64>();
    std::fs::write(mark(core), serde_json::to_vec(&json!({"at": crate::util::now_ms(), "bytes": bytes, "pipBytes": pip_bytes as u64}))?)?;
    tracing::info!("「更准的对时间」装好了：pip 下载 {}，占 {}", ws::mb(pip_bytes), ws::mb(bytes as f64));
    on(1.0, tr!("「更准的对时间」可以用了"), Some(0));
    Ok(pack_status(core))
}

/// 删掉「更准的对时间」：环境和两个模型（连同 Hugging Face 的锁文件），不动语音识别的
pub async fn remove(core: &Core) -> Result<()> {
    let m = models_dir(core);
    let mut paths = vec![venv(core)];
    for d in MODEL_DIRS {
        paths.push(m.join(d));
        paths.push(m.join(".locks").join(d));
    }
    for p in paths {
        if p.exists() {
            tokio::fs::remove_dir_all(&p).await.with_context(|| tr!("删不掉 {path}", path = p.display()))?;
        }
    }
    // 只放了这两个模型的锁的目录：空了就删
    let locks = m.join(".locks");
    if std::fs::read_dir(&locks).is_ok_and(|mut rd| rd.next().is_none()) {
        let _ = std::fs::remove_dir(&locks);
    }
    Ok(())
}

// ---------------------------------------------------------------- 测试用

/// 测试不跑模型：用系统的 python3 跑 `plan --words`（喂现成的「识别结果」），当作装了语音识别、没装「更准的对时间」。
/// 按数据目录登记（测试是并行跑的，别的测试的 Core 不受影响）
#[cfg(test)]
pub(crate) mod testkit {
    use crate::Core;
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    #[derive(Clone)]
    pub struct Fake {
        pub python: PathBuf,
        /// 逐词结果：`{"word", "start", "end"}`，时间是这段音频的
        pub words: Vec<serde_json::Value>,
    }

    static FAKE: Mutex<Option<HashMap<PathBuf, Fake>>> = Mutex::new(None);
    static NO_PACK: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    static LAST: Mutex<Option<HashMap<PathBuf, (super::Report, crate::music::lyrics::Lyrics)>>> = Mutex::new(None);

    pub fn fake(core: &Core) -> Option<Fake> {
        FAKE.lock().unwrap().as_ref()?.get(&core.paths.data).cloned()
    }

    pub fn set(core: &Core, f: Option<Fake>) {
        let mut g = FAKE.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        match f {
            Some(f) => m.insert(core.paths.data.clone(), f),
            None => m.remove(&core.paths.data),
        };
    }

    /// 当作没装「更准的对时间」（真模型的测试拿同一份组件分别测两种情况；那些测试只在类 Unix 上编）
    #[cfg_attr(not(unix), allow(dead_code))]
    pub fn no_pack(core: &Core, on: bool) {
        let mut g = NO_PACK.lock().unwrap();
        g.retain(|p| p != &core.paths.data);
        if on {
            g.push(core.paths.data.clone());
        }
    }

    pub fn no_pack_set(core: &Core) -> bool {
        NO_PACK.lock().unwrap().contains(&core.paths.data)
    }

    /// 记下这个 Core 最后一次对时间的情况和对出来的歌词（整条加入的测试拿它看用了多久、多少内存；端到端拿歌词和 AMLL 比）
    pub fn record(core: &Core, r: &super::Report, l: &crate::music::lyrics::Lyrics) {
        LAST.lock().unwrap().get_or_insert_with(HashMap::new).insert(core.paths.data.clone(), (r.clone(), l.clone()));
    }

    pub fn take(core: &Core) -> Option<(super::Report, crate::music::lyrics::Lyrics)> {
        LAST.lock().unwrap().as_mut()?.remove(&core.paths.data)
    }

    pub fn last(core: &Core) -> Option<super::Report> {
        take(core).map(|x| x.0)
    }

    /// 系统里能跑脚本的 python3（3.9 起）；没有就回 None
    pub fn python() -> Option<PathBuf> {
        let p = crate::tools::which("python3")?;
        let ok = std::process::Command::new(&p).args(["-c", "import sys; assert sys.version_info >= (3, 9)"]).status().map(|s| s.success()).unwrap_or(false);
        ok.then_some(p)
    }

    /// 一行歌词按「识别结果」的样子摊开：中日文每个字一个、拼音文字每个词一个，从 `start` 起每个 `step` 秒
    pub fn words_for(text: &str, start: f64, step: f64) -> Vec<serde_json::Value> {
        let cjk = text.chars().any(crate::music::lyrics::is_cjk);
        let pieces: Vec<String> = if cjk { text.chars().filter(|c| c.is_alphanumeric()).map(|c| c.to_string()).collect() } else { text.split_whitespace().map(|w| format!(" {w}")).collect() };
        pieces.iter().enumerate().map(|(k, w)| serde_json::json!({"word": w, "start": start + k as f64 * step, "end": start + (k as f64 + 0.8) * step})).collect()
    }
}

#[cfg(test)]
mod tests;
