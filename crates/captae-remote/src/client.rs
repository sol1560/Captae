//! 手机端的 Rust 客户端（feature `client`），之后由 crates/captae-mobile 包给 Swift / Kotlin。接入说明见 CLIENT.md。
//!
//! - 配对：扫二维码（[`pair_qr`]，按二维码里的指纹钉死证书）或者 6 位数（[`pair_code`]，SPAKE2，看到的证书指纹绑进确认码）。
//!   拿到的 [`Credentials`] 里有设备令牌，手机存进 iOS 钥匙串 / Android Keystore。
//! - 之后每个连接都按指纹钉死证书（[`Client`]），不看系统根证书、不看主机名。
//! - 自己部署的服务器（1.0 第 3 阶段）是另一种连法：[`pair_server`] 拿网页上二维码里的一次性配对值换令牌，[`Client::for_server`] 连它。
//!   地址是一个 https 的域名，证书走系统的校验（不钉指纹），走手机上设的代理；别的（调接口、实时事件、断点续传）是同一份代码。
//! - 实时事件（[`Client::subscribe`]）：WebSocket，断了自动重连（1、2、4… 最多 30 秒），每次连上先收一份任务快照；被撤销了就停。
//! - 错误：服务端的回应变成 [`RemoteError`]（`code` 见 `proto::code`）；连不上、证书对不上另有代码（[`code`]）。
//!   给人看的文字由 App 按代码自己写（这里的 message 只给开发者看，不跟界面语言走）。

use crate::proto::{self, AddJob, ExportReq, LibQuery, PairLink, Paired, PhoneHello, ServerLink, ServerPaired, SpakeFinish, SpakeStart, SpakeStarted};
use anyhow::{anyhow, Context, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

/// 客户端自己的错误代码（服务端的见 `proto::code`）
pub mod code {
    /// 所有地址都连不上（不在同一个 Wi-Fi、电脑没开 Captae、没打开「让手机连接」）
    pub const UNREACHABLE: &str = "UNREACHABLE";
    /// 连上的机器证书对不上（不是配对过的那台电脑，或者电脑重新生成了证书）
    pub const CERT_MISMATCH: &str = "CERT_MISMATCH";
    /// 6 位数配对：电脑的确认码对不上（6 位数输错了，或者中间有人冒充电脑）
    pub const PAIR_MISMATCH: &str = "PAIR_MISMATCH";
    /// 二维码不是 Captae 的
    pub const BAD_LINK: &str = "BAD_LINK";
    /// 服务器的证书这台手机不认（过期了、不是签给这个域名的、签它的机构系统不信）
    pub const CERT_UNTRUSTED: &str = "CERT_UNTRUSTED";
    /// 那个地址上不是能和手机说话的 Captae 服务器（地址不对，或者服务器上的 Captae 太旧，还没有给手机的入口）
    pub const NOT_CAPTAE: &str = "NOT_CAPTAE";
}

/// 服务端回的错误，或者客户端认出来的几种情况
#[derive(Debug, Clone)]
pub struct RemoteError {
    /// HTTP 状态码；客户端自己认出来的是 0
    pub status: u16,
    pub code: String,
    pub message: String,
    /// 下载失败的详情（和桌面端同一套错误码：need_login、network……），`code` 是 FAILED 时可能有
    pub fail: Option<Value>,
    /// 配对码错了还能试几次
    pub left: Option<u32>,
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}（{}）", self.message, self.code)
    }
}

impl std::error::Error for RemoteError {}

fn local_err(code: &str, msg: &str) -> anyhow::Error {
    anyhow::Error::new(RemoteError { status: 0, code: code.into(), message: msg.into(), fail: None, left: None })
}

/// 错误链里的代码（服务端的或者客户端的）
pub fn error_code(e: &anyhow::Error) -> Option<&str> {
    e.chain().find_map(|c| c.downcast_ref::<RemoteError>()).map(|r| r.code.as_str())
}

pub fn remote_error(e: &anyhow::Error) -> Option<&RemoteError> {
    e.chain().find_map(|c| c.downcast_ref::<RemoteError>())
}

// ------------------------------------------------------------------ 钉死证书

/// 证书校验：只认指纹（`want` 为 None 时什么证书都收，只记下看到的指纹，6 位数配对的第一步用）。
/// 握手签名照常校验：对方确实有这张证书的私钥
#[derive(Debug)]
struct Pin {
    want: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
    mismatch: Arc<AtomicBool>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Pin {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let got = proto::fingerprint(end.as_ref());
        *self.seen.lock().unwrap() = Some(got.clone());
        match &self.want {
            Some(w) if !proto::same(w, &got) => {
                self.mismatch.store(true, Ordering::SeqCst);
                Err(rustls::Error::General("certificate fingerprint mismatch".into()))
            }
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub(crate) struct Tls {
    pub(crate) config: Arc<rustls::ClientConfig>,
    seen: Arc<Mutex<Option<String>>>,
    mismatch: Arc<AtomicBool>,
}

pub(crate) fn tls(want: Option<&str>) -> Tls {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let (seen, mismatch) = (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)));
    let pin = Pin { want: want.map(str::to_string), seen: seen.clone(), mismatch: mismatch.clone(), provider: provider.clone() };
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring 支持默认的 TLS 版本")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(pin))
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Tls { config: Arc::new(config), seen, mismatch }
}

pub(crate) fn http_client(t: &Tls, total: Option<Duration>) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .use_preconfigured_tls((*t.config).clone())
        // 局域网地址，不走手机上设的代理
        .no_proxy()
        .connect_timeout(Duration::from_secs(4))
        .read_timeout(Duration::from_secs(30))
        .user_agent(concat!("Captae-Remote/", env!("CARGO_PKG_VERSION")));
    if let Some(t) = total {
        b = b.timeout(t);
    }
    Ok(b.build()?)
}

/// 回应 → JSON；不是 2xx 的变成 RemoteError
async fn json_of(r: reqwest::Response) -> Result<Value> {
    let st = r.status();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    if st.is_success() {
        return Ok(v);
    }
    Err(anyhow::Error::new(RemoteError {
        status: st.as_u16(),
        code: v["code"].as_str().unwrap_or("FAILED").to_string(),
        message: v["error"].as_str().unwrap_or("request failed").to_string(),
        fail: v.get("fail").cloned().filter(|f| !f.is_null()),
        left: v["left"].as_u64().map(|n| n as u32),
    }))
}

/// 发请求出错时：证书对不上就说证书对不上，其余是连不上
fn send_err(t: &Tls, e: reqwest::Error) -> anyhow::Error {
    if t.mismatch.load(Ordering::SeqCst) {
        return local_err(code::CERT_MISMATCH, "the computer's certificate does not match the paired one");
    }
    if e.is_connect() || e.is_timeout() {
        return local_err(code::UNREACHABLE, &format!("cannot reach the computer: {e}"));
    }
    anyhow::Error::new(e)
}

// ------------------------------------------------------------------ 配对

/// 手机记住的一台电脑：配对时拿到，存进钥匙串 / Keystore（令牌是秘密，其余可以放普通存储）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    /// 电脑名
    pub name: String,
    /// 证书指纹：这台电脑的身份（地址会变，指纹不变）
    pub fp: String,
    /// 地址，按优先顺序（上次连上的放第一个）
    pub hosts: Vec<String>,
    pub port: u16,
    /// 设备令牌（256 位）
    pub token: String,
    /// 电脑给这台手机编的号
    pub device: String,
}

/// 扫二维码配对：按二维码里的指纹连，用一次性码换令牌。地址挨个试
pub async fn pair_qr(link: &PairLink, phone: &PhoneHello) -> Result<Credentials> {
    let t = tls(Some(&link.fp));
    let http = http_client(&t, Some(Duration::from_secs(15)))?;
    let mut last = None;
    for h in &link.hosts {
        let url = format!("{}/v1/pair", proto::base_url(h, link.port));
        let body = json!({"code": link.code, "name": phone.name, "platform": phone.platform});
        match http.post(&url).json(&body).send().await {
            Ok(r) => {
                let p: Paired = serde_json::from_value(json_of(r).await?)?;
                let mut hosts = vec![h.clone()];
                hosts.extend(link.hosts.iter().filter(|x| *x != h).cloned());
                return Ok(Credentials { name: p.name, fp: link.fp.clone(), hosts, port: link.port, token: p.token, device: p.device });
            }
            Err(e) => last = Some(send_err(&t, e)),
        }
        if t.mismatch.load(Ordering::SeqCst) {
            break;
        }
    }
    Err(last.unwrap_or_else(|| local_err(code::BAD_LINK, "no address in the link")))
}

/// 6 位数配对（Bonjour 发现了这台电脑、用户输了电脑上显示的 6 位数）。
/// 第一步什么证书都收、记下看到的指纹；电脑的确认码里绑着它自己的指纹，对上了才说明对面知道 6 位数、而且就是这张证书。
/// 第二步按这个指纹钉死再连，拿令牌（中间人换不了证书、也拿不到令牌）
pub async fn pair_code(host: &str, port: u16, digits: &str, phone: &PhoneHello) -> Result<Credentials> {
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let digits: String = digits.chars().filter(|c| c.is_ascii_digit()).collect();
    let base = proto::base_url(host, port);
    let (st, msg_phone) = Spake2::<Ed25519Group>::start_a(&Password::new(digits.as_bytes()), &Identity::new(proto::SPAKE_ID_PHONE), &Identity::new(proto::SPAKE_ID_DESKTOP));
    let t = tls(None);
    let http = http_client(&t, Some(Duration::from_secs(15)))?;
    let r = http.post(format!("{base}/v1/pair/start")).json(&SpakeStart { msg: proto::b64(&msg_phone) }).send().await.map_err(|e| send_err(&t, e))?;
    let started: SpakeStarted = serde_json::from_value(json_of(r).await?)?;
    let fp = t.seen.lock().unwrap().clone().ok_or_else(|| anyhow!("no certificate seen"))?;
    let msg_desktop = proto::unb64(&started.msg).context("bad server message")?;
    let key = st.finish(&msg_desktop).map_err(|_| local_err(code::PAIR_MISMATCH, "SPAKE2 failed"))?;
    let theirs = proto::unb64(&started.confirm).unwrap_or_default();
    if !proto::spake_check(&key, b"desktop", &fp, &msg_phone, &msg_desktop, &theirs) {
        return Err(local_err(code::PAIR_MISMATCH, "the code is wrong, or this is not the computer it claims to be"));
    }
    let mine = proto::spake_confirm(&key, b"phone", &fp, &msg_phone, &msg_desktop);
    // 第二步：按刚确认过的指纹钉死
    let t2 = tls(Some(&fp));
    let http2 = http_client(&t2, Some(Duration::from_secs(15)))?;
    let fin = SpakeFinish { session: started.session, confirm: proto::b64(&mine), phone: phone.clone() };
    let r = http2.post(format!("{base}/v1/pair/finish")).json(&fin).send().await.map_err(|e| send_err(&t2, e))?;
    let p: Paired = serde_json::from_value(json_of(r).await?)?;
    Ok(Credentials { name: p.name, fp, hosts: vec![host.to_string()], port, token: p.token, device: p.device })
}

// ------------------------------------------------------------------ 已配对以后

/// 连着一台配对过的电脑
pub struct Client {
    creds: Mutex<Credentials>,
    /// 现在用的地址
    host: Mutex<String>,
    tls: Tls,
    http: reqwest::Client,
    /// 下文件用：没有总时长限制（只有读超时）
    dl: reqwest::Client,
    /// 连的是自己部署的服务器（不是局域网里的电脑）
    server: Option<ServerSide>,
}

/// 实时事件
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteEvent {
    /// 连上了（每次重连也发）
    Connected,
    /// 任务快照：连上时、推送落下了时。收到它就用它整个替换电脑上的任务列表
    Jobs(Vec<Value>),
    Job(Value),
    JobRemoved(u64),
    Finished { id: u64, title: String, asset_id: Option<i64> },
    Library,
    /// 手机发起的一次「按剪辑方案导出」变了（进度、做完、出错、取消）。电脑端 1.0 起有
    Export(Value),
    /// 断开了，等一会儿自动重连。`reason` 只给开发者看
    Disconnected { reason: String, retry_in: Duration },
    /// 这台手机在电脑上被撤销了：不再重连，App 应该删掉这台电脑的令牌
    Revoked,
}

impl Client {
    /// 建好客户端（不联网）
    pub fn new(creds: Credentials) -> Result<Client> {
        let t = tls(Some(&creds.fp));
        let http = http_client(&t, Some(Duration::from_secs(60)))?;
        let dl = http_client(&t, None)?;
        let host = creds.hosts.first().cloned().unwrap_or_default();
        Ok(Client { creds: Mutex::new(creds), host: Mutex::new(host), tls: t, http, dl, server: None })
    }

    /// 建好客户端并找一个连得上的地址（挨个试 `GET /v1/me`）。连上的地址排到第一个（`credentials()` 拿去存）
    pub async fn connect(creds: Credentials) -> Result<Client> {
        let c = Client::new(creds)?;
        c.reconnect().await?;
        Ok(c)
    }

    /// 重新找地址（换了 Wi-Fi、电脑换了地址、Bonjour 发现了新地址以后）
    pub async fn reconnect(&self) -> Result<Value> {
        // 服务器只有一个地址：问一次 `/v1/me`（按用量计费的平台上第一下要把实例叫醒，等得久一点）
        if let Some(s) = &self.server {
            let r = self.http.get(format!("{}/v1/me", s.origin)).timeout(Duration::from_secs(20)).bearer_auth(self.token()).send().await.map_err(|e| self.err(e))?;
            return self.json(r).await;
        }
        let (hosts, port) = {
            let c = self.creds.lock().unwrap();
            (c.hosts.clone(), c.port)
        };
        let mut last = local_err(code::UNREACHABLE, "no address");
        for h in hosts {
            let r = self.http.get(format!("{}/v1/me", proto::base_url(&h, port))).timeout(Duration::from_secs(4)).bearer_auth(self.token()).send().await;
            match r {
                Ok(r) => {
                    // 401（被撤销）等服务端的回答直接交出去：地址是对的
                    let v = self.json(r).await;
                    *self.host.lock().unwrap() = h.clone();
                    let mut c = self.creds.lock().unwrap();
                    c.hosts.retain(|x| *x != h);
                    c.hosts.insert(0, h);
                    return v;
                }
                Err(e) => {
                    last = self.err(e);
                    if error_code(&last) == Some(code::CERT_MISMATCH) {
                        break;
                    }
                }
            }
        }
        Err(last)
    }

    /// 换地址（Bonjour 按指纹找到这台电脑的新地址）。新的排在前面，旧的留着
    pub fn add_hosts(&self, hosts: &[String], port: Option<u16>) {
        let mut c = self.creds.lock().unwrap();
        for h in hosts.iter().rev() {
            c.hosts.retain(|x| x != h);
            c.hosts.insert(0, h.clone());
        }
        if let Some(p) = port {
            c.port = p;
        }
    }

    /// 现在的配对信息（地址按最近连上的排了序）
    pub fn credentials(&self) -> Credentials {
        self.creds.lock().unwrap().clone()
    }

    fn token(&self) -> String {
        self.creds.lock().unwrap().token.clone()
    }

    fn base(&self) -> String {
        if let Some(s) = &self.server {
            return s.origin.clone();
        }
        proto::base_url(&self.host.lock().unwrap(), self.creds.lock().unwrap().port)
    }

    /// 发请求出错 → 带代码的错误（两种连法各有各的认法）
    fn err(&self, e: reqwest::Error) -> anyhow::Error {
        match &self.server {
            Some(_) => server_err(e),
            None => send_err(&self.tls, e),
        }
    }

    /// 回应 → JSON（[`json_of`]）。连服务器时中间那层（反向代理、平台）回的 502 / 503 / 504 当成连不上
    async fn json(&self, r: reqwest::Response) -> Result<Value> {
        let v = json_of(r).await;
        if self.server.is_some() {
            return v.map_err(gateway_as_unreachable);
        }
        v
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let r = self.http.get(format!("{}{path}", self.base())).bearer_auth(self.token()).send().await.map_err(|e| self.err(e))?;
        self.json(r).await
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value> {
        let r = self.http.post(format!("{}{path}", self.base())).bearer_auth(self.token()).json(body).send().await.map_err(|e| self.err(e))?;
        self.json(r).await
    }

    /// `{device, name, computer, version}`
    pub async fn me(&self) -> Result<Value> {
        self.get("/v1/me").await
    }

    /// `{app, v, version, name, caps}`：电脑端的版本和它会什么（`caps`，名字见 `proto::cap`）。0.5.0 的电脑端没有 `caps`
    pub async fn info(&self) -> Result<Value> {
        self.get("/v1/info").await
    }

    /// 这台电脑会的事（`proto::cap` 里的名字）。0.5.0 的电脑端回空的：新地址不要调、新参数不要带
    pub async fn caps(&self) -> Result<Vec<String>> {
        Ok(self.info().await?["caps"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect()).unwrap_or_default())
    }

    async fn put(&self, path: &str, body: &Value) -> Result<Value> {
        let r = self.http.put(format!("{}{path}", self.base())).bearer_auth(self.token()).json(body).send().await.map_err(|e| self.err(e))?;
        self.json(r).await
    }

    // ---- 1.0 第 4 阶段：剪辑方案、时间轴、导出、能不能放。都要电脑报了对应的能力才调

    /// 这条素材的剪辑方案：`{v, segments: [{id, start, end}], cut, pad}`（能力 `edl`）
    pub async fn edl_get(&self, id: i64) -> Result<Value> {
        self.get(&format!("/v1/library/{id}/edl")).await
    }

    /// 存剪辑方案（整份换掉），回存下的那一份
    pub async fn edl_set(&self, id: i64, edl: &Value) -> Result<Value> {
        self.put(&format!("/v1/library/{id}/edl"), edl).await
    }

    /// 关键帧：`{keys, total, from, to}`（能力 `timeline`）
    pub async fn keyframes(&self, id: i64, from: Option<f64>, to: Option<f64>) -> Result<Value> {
        self.get_query(&format!("/v1/library/{id}/keyframes"), json!({"from": from, "to": to})).await
    }

    /// 时间轴的一张小图（JPEG）：`tier_ms` 是哪一级（相邻两张隔多少毫秒），`idx` 是这一级里的第几张
    pub async fn frame(&self, id: i64, tier_ms: u64, idx: u64) -> Result<Vec<u8>> {
        let url = format!("{}/v1/library/{id}/frame?tier={tier_ms}&idx={idx}", self.base());
        let r = self.http.get(url).bearer_auth(self.token()).send().await.map_err(|e| self.err(e))?;
        if !r.status().is_success() {
            return Err(self.json(r).await.err().unwrap_or_else(|| anyhow!("no frame")));
        }
        Ok(r.bytes().await?.to_vec())
    }

    /// 波形：n 个 0..1 的峰值。带 `from` / `to` 是那一段的
    pub async fn waveform(&self, id: i64, n: Option<usize>, from: Option<f64>, to: Option<f64>) -> Result<Vec<f32>> {
        let v = self.get_query(&format!("/v1/library/{id}/waveform"), json!({"n": n, "from": from, "to": to})).await?;
        Ok(v["peaks"].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default())
    }

    /// 按存着的剪辑方案在电脑上导出（能力 `export`）。马上回这次导出的任务，进度看 [`RemoteEvent::Export`]
    pub async fn export(&self, req: &ExportReq) -> Result<Value> {
        Ok(self.post("/v1/exports", &serde_json::to_value(req)?).await?["task"].clone())
    }

    /// 手机发起的导出，新的在前
    pub async fn exports(&self) -> Result<Vec<Value>> {
        Ok(self.get("/v1/exports").await?.as_array().cloned().unwrap_or_default())
    }

    /// 取消一次导出。已经结束的回 false
    pub async fn export_cancel(&self, task: u64) -> Result<bool> {
        Ok(self.post(&format!("/v1/exports/{task}/cancel"), &json!({})).await?["ok"].as_bool().unwrap_or(false))
    }

    /// 系统播放器能不能放：`{play: direct / remux / no, reason, container, video, audio, bytes, …}`（能力 `playable`）
    pub async fn playable(&self, id: i64) -> Result<Value> {
        self.get(&format!("/v1/library/{id}/playable")).await
    }

    /// 按画面内容搜（能力 `frames_search`，电脑端的地址在搜索那一块里）：`{status, total, groups: [{asset, hits: [{at, score}], more}]}`
    pub async fn frames_search(&self, q: &str, kind: Option<&str>) -> Result<Value> {
        self.get_query("/v1/frames/search", json!({"q": q, "kind": kind})).await
    }

    /// 准备换好封装的那一份：`{state: ready / running, pct, bytes}`
    pub async fn prepare(&self, id: i64) -> Result<Value> {
        self.post(&format!("/v1/library/{id}/prepare"), &json!({})).await
    }

    /// 同 [`Client::file_range`]，取的是换好封装的那一份
    pub async fn stream_range(&self, id: i64, start: u64, end: u64) -> Result<(Vec<u8>, u64)> {
        self.range_of(&format!("/v1/library/{id}/stream"), start, end).await
    }

    /// 电脑上的全部任务（字段和桌面端 `Job` 一样，见 apps/desktop/src/lib/types.ts；没有 path，本机封面去掉了）
    pub async fn jobs(&self) -> Result<Vec<Value>> {
        Ok(self.get("/v1/jobs").await?.as_array().cloned().unwrap_or_default())
    }

    /// 加一个任务，回新任务
    pub async fn add(&self, a: &AddJob) -> Result<Value> {
        self.post("/v1/jobs", &serde_json::to_value(a)?).await
    }

    /// 任务操作：toggle / pause / resume / now / up / down / cancel / remove / retry / segretry / pickgo / stop（和桌面端 `JobAction` 一样）
    pub async fn action(&self, id: u64, action: &str) -> Result<()> {
        self.post(&format!("/v1/jobs/{id}/action"), &json!({"action": action})).await.map(|_| ())
    }

    /// M3U8 选清晰度（`vars` 里的第几档）
    pub async fn set_variant(&self, id: u64, index: usize) -> Result<()> {
        self.post(&format!("/v1/jobs/{id}/variant"), &json!({"index": index})).await.map(|_| ())
    }

    /// 播放列表选条目（`entries[].id`，`["all"]` = 全部），回新建的任务
    pub async fn choose_entries(&self, id: u64, ids: &[String]) -> Result<Vec<Value>> {
        Ok(self.post(&format!("/v1/jobs/{id}/entries"), &json!({"ids": ids})).await?.as_array().cloned().unwrap_or_default())
    }

    /// 读取视频信息（标题、时长、封面、各清晰度大小），电脑上读
    pub async fn probe(&self, url: &str) -> Result<Value> {
        self.post("/v1/probe", &json!({"url": url})).await
    }

    /// GET 带查询参数（`q` 里是 null 的不带）
    async fn get_query(&self, path: &str, q: Value) -> Result<Value> {
        let mut u = url::Url::parse(&format!("{}{path}", self.base()))?;
        {
            let mut qp = u.query_pairs_mut();
            if let Value::Object(m) = q {
                for (k, v) in m {
                    let s = match v {
                        Value::Null => continue,
                        Value::String(s) => s,
                        other => other.to_string(),
                    };
                    qp.append_pair(&k, &s);
                }
            }
        }
        let r = self.http.get(u).bearer_auth(self.token()).send().await.map_err(|e| self.err(e))?;
        self.json(r).await
    }

    /// 素材库：`{items: [...], total}`
    pub async fn library(&self, q: &LibQuery) -> Result<Value> {
        self.get_query("/v1/library", serde_json::to_value(q)?).await
    }

    /// 素材库的分类：`{items: [{id, name, desc, sort, count, …}], none}`（`none` 是未分类的条数）。电脑端 1.0 起有；旧的电脑端回 `NOT_ALLOWED`
    pub async fn categories(&self) -> Result<Value> {
        self.get("/v1/categories").await
    }

    /// 某条素材的逐句字幕：`{lang, langs, cues: [{start, end, text}]}`。`lang` 不给是原文那一份。电脑端 1.0 起有
    pub async fn cues(&self, id: i64, lang: Option<&str>) -> Result<Value> {
        self.get_query("/v1/cues", json!({"id": id, "lang": lang})).await
    }

    /// 搜台词：`{total, assets, groups: [{asset, lines, more}]}`。`kind` 是 video / audio（不给就都找），`per` 是每个素材给前几句（不给是 3）。电脑端 1.0 起有
    pub async fn cues_search(&self, q: &str, kind: Option<&str>, per: Option<usize>) -> Result<Value> {
        self.get_query("/v1/cues/search", json!({"q": q, "kind": kind, "per": per})).await
    }

    pub async fn asset(&self, id: i64) -> Result<Value> {
        self.get(&format!("/v1/library/{id}")).await
    }

    /// 素材的封面（JPEG）
    pub async fn thumb(&self, id: i64) -> Result<Vec<u8>> {
        let r = self.http.get(format!("{}/v1/library/{id}/thumb", self.base())).bearer_auth(self.token()).send().await.map_err(|e| self.err(e))?;
        if !r.status().is_success() {
            return Err(self.json(r).await.unwrap_err());
        }
        Ok(r.bytes().await?.to_vec())
    }

    /// 取素材文件的一段（含两端），回这段数据和文件总大小
    pub async fn file_range(&self, id: i64, start: u64, end: u64) -> Result<(Vec<u8>, u64)> {
        self.range_of(&format!("/v1/library/{id}/file"), start, end).await
    }

    async fn range_of(&self, path: &str, start: u64, end: u64) -> Result<(Vec<u8>, u64)> {
        let r = self
            .dl
            .get(format!("{}{path}", self.base()))
            .bearer_auth(self.token())
            .header("range", format!("bytes={start}-{end}"))
            .send()
            .await
            .map_err(|e| self.err(e))?;
        if r.status().as_u16() != 206 {
            return Err(self.json(r).await.err().unwrap_or_else(|| anyhow!("server ignored Range")));
        }
        let total = total_of(r.headers()).unwrap_or(0);
        Ok((r.bytes().await?.to_vec(), total))
    }

    /// 把素材文件下到 `dest`，断点续传：`dest` 已经有一部分就从那里接着下（`dest` 旁边的 `.etag` 记着文件的版本，
    /// 电脑上的文件换过了就从头下）。`progress(已下, 总共)`。回文件总大小
    pub async fn download_to(&self, id: i64, dest: &Path, mut progress: impl FnMut(u64, u64) + Send) -> Result<u64> {
        let tag_file = {
            let mut s = dest.as_os_str().to_owned();
            s.push(".etag");
            std::path::PathBuf::from(s)
        };
        let have = tokio::fs::metadata(dest).await.map(|m| m.len()).unwrap_or(0);
        let etag = tokio::fs::read_to_string(&tag_file).await.ok().filter(|t| !t.is_empty());
        let mut req = self.dl.get(format!("{}/v1/library/{id}/file", self.base())).bearer_auth(self.token());
        if have > 0 {
            if let Some(t) = &etag {
                req = req.header("range", format!("bytes={have}-")).header("if-range", t.trim());
            }
        }
        let mut r = req.send().await.map_err(|e| self.err(e))?;
        let st = r.status().as_u16();
        if st == 416 && have > 0 {
            // 已经下完了
            let _ = tokio::fs::remove_file(&tag_file).await;
            return Ok(have);
        }
        if st != 200 && st != 206 {
            return Err(self.json(r).await.unwrap_err());
        }
        // 接着下的前提是那头的文件还是原来那个版本。靠的是 If-Range：版本换了那头应该回 200、给整个文件。
        // 但不是每个地方都认它（文件在对象存储里时，这个请求被转到对象存储的限时地址上，有的对象存储只看 Range）：
        // 回了 206、版本却和记着的不一样，就是没认。这时接着写会把两个版本拼成一个文件，所以丢掉这次的回话、从头下
        if st == 206 {
            let norm = |t: &str| t.trim().trim_start_matches("W/").trim_matches('"').to_string();
            let now = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(norm);
            if let (Some(old), Some(now)) = (etag.as_deref().map(norm), now) {
                if old != now {
                    drop(r);
                    let _ = tokio::fs::remove_file(dest).await;
                    let _ = tokio::fs::remove_file(&tag_file).await;
                    return Box::pin(self.download_to(id, dest, progress)).await;
                }
            }
        }
        if let Some(t) = r.headers().get("etag").and_then(|v| v.to_str().ok()) {
            tokio::fs::write(&tag_file, t).await?;
        }
        // 按位置写、不用追加：上一次下载被中途丢掉时，tokio 可能还有一笔写入在后台没落盘（暂停后马上继续），
        // 追加会把那笔写到新数据后面；按位置写的话同一个偏移量上的内容一样，先落后落都对。
        // 从头下时先删掉旧文件再建新的：还没落盘的旧写入落到已经删掉的那个文件上，不碰新文件
        let (mut f, mut got, total) = if st == 206 {
            use tokio::io::AsyncSeekExt;
            let mut f = tokio::fs::OpenOptions::new().write(true).open(dest).await?;
            f.seek(std::io::SeekFrom::Start(have)).await?;
            (f, have, total_of(r.headers()).unwrap_or(0))
        } else {
            let _ = tokio::fs::remove_file(dest).await;
            let f = tokio::fs::File::create(dest).await?;
            (f, 0, r.content_length().unwrap_or(0))
        };
        progress(got, total);
        while let Some(chunk) = r.chunk().await.map_err(|e| self.err(e))? {
            f.write_all(&chunk).await?;
            got += chunk.len() as u64;
            progress(got, total);
        }
        f.flush().await?;
        if total > 0 && got != total {
            return Err(local_err(code::UNREACHABLE, "connection closed before the file finished"));
        }
        let _ = tokio::fs::remove_file(&tag_file).await;
        Ok(got)
    }

    /// 订阅实时事件。断了自动重连，丢掉返回的 [`Subscription`] 就停
    pub fn subscribe(self: &Arc<Self>) -> Subscription {
        self.subscribe_every(Duration::from_secs(30))
    }

    /// 同 [`Client::subscribe`]，重连的等待时间最多 `max_wait`（1、2、4… 封顶）。
    /// 手机在前台时每 15 秒找一次电脑（work/mobile/PLAN.md 5.3「离线队列」），crates/captae-mobile 用它
    pub fn subscribe_every(self: &Arc<Self>, max_wait: Duration) -> Subscription {
        let (tx, rx) = mpsc::channel(256);
        let me = self.clone();
        let max_wait = max_wait.max(Duration::from_secs(1));
        let task = tokio::spawn(async move { me.event_loop(tx, max_wait).await });
        Subscription { rx, task }
    }

    async fn event_loop(self: Arc<Self>, tx: mpsc::Sender<RemoteEvent>, max_wait: Duration) {
        let mut wait = Duration::from_secs(1);
        loop {
            // 两种连法连上以后是同一段（`pump`）：局域网的自己接 TLS（钉证书），服务器的走 reqwest 的升级
            let opened = match &self.server {
                Some(s) => match self.ws_upgrade(s).await {
                    Ok(ws) => Ok(pump(ws, &tx, &mut wait).await),
                    Err(e) => Err(e),
                },
                None => match self.ws_connect().await {
                    Ok(ws) => Ok(pump(ws, &tx, &mut wait).await),
                    Err(e) => Err(e),
                },
            };
            let reason = match opened {
                Ok(Some(reason)) => reason,
                // 订阅丢掉了，或者被撤销了：不再连
                Ok(None) => return,
                Err(e) => {
                    // 升级时就被拒（401）：被撤销了
                    if error_code(&e) == Some(proto::code::UNAUTHORIZED) {
                        let _ = tx.send(RemoteEvent::Revoked).await;
                        return;
                    }
                    // 连不上当前地址：换着地址再找（服务器只有一个地址，不用换）
                    if self.server.is_none() {
                        let _ = self.reconnect().await;
                    }
                    format!("{e:#}")
                }
            };
            if tx.send(RemoteEvent::Disconnected { reason, retry_in: wait }).await.is_err() {
                return;
            }
            tokio::time::sleep(wait).await;
            wait = (wait * 2).min(max_wait);
        }
    }

    async fn ws_connect(&self) -> Result<tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<tokio::net::TcpStream>>> {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        let host = self.host.lock().unwrap().clone();
        let port = self.creds.lock().unwrap().port;
        let tcp = tokio::time::timeout(Duration::from_secs(4), tokio::net::TcpStream::connect((host.as_str(), port)))
            .await
            .map_err(|_| local_err(code::UNREACHABLE, "connect timeout"))?
            .map_err(|e| local_err(code::UNREACHABLE, &e.to_string()))?;
        let name = ServerName::try_from(host.clone()).map_err(|_| anyhow!("bad host {host}"))?;
        let tls = tokio_rustls::TlsConnector::from(self.tls.config.clone()).connect(name, tcp).await.map_err(|e| {
            if self.tls.mismatch.load(Ordering::SeqCst) {
                local_err(code::CERT_MISMATCH, "the computer's certificate does not match the paired one")
            } else {
                local_err(code::UNREACHABLE, &e.to_string())
            }
        })?;
        let mut req = format!("{}/v1/events", proto::base_url(&host, port).replacen("https://", "wss://", 1)).into_client_request()?;
        req.headers_mut().insert("authorization", format!("Bearer {}", self.token()).parse()?);
        match tokio_tungstenite::client_async(req, tls).await {
            Ok((ws, _)) => Ok(ws),
            Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
                let st = r.status().as_u16();
                let code = if st == 401 { proto::code::UNAUTHORIZED } else { "FAILED" };
                Err(anyhow::Error::new(RemoteError { status: st, code: code.into(), message: format!("websocket refused ({st})"), fail: None, left: None }))
            }
            Err(e) => Err(e.into()),
        }
    }
}

fn total_of(h: &reqwest::header::HeaderMap) -> Option<u64> {
    h.get("content-range")?.to_str().ok()?.rsplit('/').next()?.parse().ok()
}

/// 服务端推来的一条 → 事件
pub fn parse_event(s: &str) -> Option<RemoteEvent> {
    let v: Value = serde_json::from_str(s).ok()?;
    Some(match v["type"].as_str()? {
        "jobs" => RemoteEvent::Jobs(v["jobs"].as_array().cloned().unwrap_or_default()),
        "job" => RemoteEvent::Job(v["job"].clone()),
        "job_removed" => RemoteEvent::JobRemoved(v["id"].as_u64()?),
        "finished" => RemoteEvent::Finished { id: v["id"].as_u64()?, title: v["title"].as_str().unwrap_or_default().to_string(), asset_id: v["asset_id"].as_i64() },
        "library" => RemoteEvent::Library,
        "export" => RemoteEvent::Export(v["task"].clone()),
        _ => return None,
    })
}

/// 实时事件的订阅。丢掉它就断开、不再重连
pub struct Subscription {
    rx: mpsc::Receiver<RemoteEvent>,
    task: tokio::task::JoinHandle<()>,
}

impl Subscription {
    /// 下一条事件；被撤销以后返回 `Revoked`，再之后返回 None
    pub async fn recv(&mut self) -> Option<RemoteEvent> {
        self.rx.recv().await
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// 一条连上的实时事件连接：先报「连上了」，再一条条往外交。回 None = 不用再连了（订阅丢掉了、被撤销了）；
/// 回 Some(原因) = 断了，等一会儿再连。局域网的电脑和自己部署的服务器用的是同一段
async fn pump<S>(mut ws: tokio_tungstenite::WebSocketStream<S>, tx: &mpsc::Sender<RemoteEvent>, wait: &mut Duration) -> Option<String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;
    *wait = Duration::from_secs(1);
    if tx.send(RemoteEvent::Connected).await.is_err() {
        return None;
    }
    loop {
        // 对面每 20 秒 ping 一次：60 秒什么都没收到就当断了
        match tokio::time::timeout(Duration::from_secs(60), ws.next()).await {
            Err(_) => return Some("no message for 60s".to_string()),
            Ok(None) => return Some("closed".to_string()),
            Ok(Some(Err(e))) => return Some(e.to_string()),
            Ok(Some(Ok(Message::Close(f)))) => {
                let c = f.as_ref().map(|f| u16::from(f.code)).unwrap_or(0);
                if c == proto::CLOSE_REVOKED {
                    let _ = tx.send(RemoteEvent::Revoked).await;
                    return None;
                }
                return Some(if c == proto::CLOSE_STOPPED { "the computer stopped accepting phones".into() } else { format!("closed ({c})") });
            }
            Ok(Some(Ok(Message::Text(t)))) => {
                if let Some(ev) = parse_event(t.as_str()) {
                    if tx.send(ev).await.is_err() {
                        return None;
                    }
                }
            }
            Ok(Some(Ok(_))) => {}
        }
    }
}

// ------------------------------------------------------------------ 自己部署的服务器（1.0 第 3 阶段）

/// 手机记住的一台服务器：配对时拿到。令牌是秘密（钥匙串 / Keystore），其余可以放普通存储
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCredentials {
    /// 显示的名字（服务器的主机名）
    pub name: String,
    /// 服务器自己的编号：地址可以换，它不变。只有字母、数字、`-`、`_`（手机拿它当设备编号、缓存目录名的一部分）
    pub id: String,
    /// 对外地址，`https://主机[:端口]`
    pub origin: String,
    /// 设备令牌
    pub token: String,
    /// 服务器给这台手机编的号
    pub device: String,
}

/// 连服务器时的几样设置（都由 App 那头定）
#[derive(Debug, Clone, Default)]
pub struct ServerOptions {
    /// 手机上设的代理（`http://…`、`socks5://…`）。服务器在公网上，和下载走同一条路；局域网的电脑不走代理
    pub proxy: Option<String>,
    /// iOS / Android：用系统的证书校验（Android 上要 App 先把它初始化好）。false 时用编进程序的那份根证书。
    /// 别的系统上没有这一项的事，一律是编进程序的根证书
    pub platform_tls: bool,
}

struct ServerSide {
    origin: String,
    /// 实时事件用：只说 HTTP/1.1（升级成 WebSocket 要它），没有读超时（连接要一直开着）
    ws: reqwest::Client,
}

#[derive(Clone, Copy, PartialEq)]
enum Use {
    /// 调接口：一次请求最多 60 秒
    Api,
    /// 下文件：没有总时长限制
    Download,
    /// 实时事件
    Events,
}

/// 连服务器的 HTTP 客户端。和连电脑的不一样的地方：只发 https（跟着跳转时也是：对象存储的限时地址）、
/// 证书走系统的校验、走手机上设的代理、连接等得久一点（公网，按用量计费的平台上第一下还要把实例叫醒）。
/// 跟着跳转到别的主机时 reqwest 不带 `Authorization`：设备令牌只给服务器自己
fn server_http(o: &ServerOptions, usage: Use) -> Result<reqwest::Client> {
    let mut b = reqwest::Client::builder().https_only(true).connect_timeout(Duration::from_secs(12)).user_agent(concat!("Captae-Remote/", env!("CARGO_PKG_VERSION")));
    b = match o.proxy.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => b.proxy(reqwest::Proxy::all(p).map_err(|e| anyhow!("bad proxy: {e}"))?),
        None => b.no_proxy(),
    };
    b = match usage {
        Use::Api => b.read_timeout(Duration::from_secs(30)).timeout(Duration::from_secs(60)),
        Use::Download => b.read_timeout(Duration::from_secs(30)),
        Use::Events => b.http1_only(),
    };
    #[cfg(any(target_os = "ios", target_os = "android"))]
    if o.platform_tls {
        match platform_tls() {
            Some(tls) => b = b.use_preconfigured_tls(tls),
            None => tracing::warn!("系统的证书校验用不了，连服务器时退回编进程序的根证书"),
        }
    }
    #[cfg(feature = "test-roots")]
    for der in TEST_ROOTS.lock().unwrap().iter() {
        b = b.add_root_certificate(reqwest::Certificate::from_der(der)?);
    }
    Ok(b.build()?)
}

/// 用系统证书校验的 rustls 配置（和核心库下载时用的是同一种）：用户在系统里装的、撤掉的根证书都跟着系统走。
/// App 另外设了「再问一遍」（[`set_server_trust_check`]，Android 上有）时，系统的校验过了还要它也点头
#[cfg(any(target_os = "ios", target_os = "android"))]
fn platform_tls() -> Option<rustls::ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let b = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().ok()?;
    let mut v: Arc<dyn ServerCertVerifier> = Arc::new(rustls_platform_verifier::Verifier::new(provider).ok()?);
    if let Some(wrap) = WRAP_VERIFIER.get() {
        v = wrap(v);
    }
    if let Some(check) = SERVER_TRUST_CHECK.get() {
        v = Arc::new(AlsoAsk { inner: v, check: check.clone() });
    }
    let mut c = b.dangerous().with_custom_certificate_verifier(v).with_no_client_auth();
    c.alpn_protocols = vec![b"http/1.1".to_vec()];
    Some(c)
}

/// 给系统的证书校验再包一层（Android 上用，见 captae-mobile 的 revoked.rs；核心库的 `net.rs` 有同样的一个）
#[cfg(any(target_os = "ios", target_os = "android"))]
pub type WrapVerifier = fn(Arc<dyn ServerCertVerifier>) -> Arc<dyn ServerCertVerifier>;

#[cfg(any(target_os = "ios", target_os = "android"))]
static WRAP_VERIFIER: std::sync::OnceLock<WrapVerifier> = std::sync::OnceLock::new();

/// 只有第一次设的生效
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn set_wrap_verifier(f: WrapVerifier) {
    let _ = WRAP_VERIFIER.set(f);
}

/// 连服务器时，系统的校验过了以后再问 App 一遍的那一道：这条证书链（DER，第一张是服务器自己的）、这个主机名，认不认。
///
/// Android 上用得着：`rustls-platform-verifier` 在 Android 上拿「系统证书 + 用户装的证书」直接校验，
/// **不看 App 自己的网络安全配置**，所以正式版也会认用户装的根证书。App 那头（`captae-mobile` 的 `android.rs`）
/// 按网络安全配置再判一次：正式版只认系统自带的，debug 包另外认用户装的。iOS 上不设
pub type ServerTrustCheck = Arc<dyn Fn(&[&[u8]], &str) -> bool + Send + Sync>;

static SERVER_TRUST_CHECK: std::sync::OnceLock<ServerTrustCheck> = std::sync::OnceLock::new();

/// 设「再问一遍」的那一道（整个进程一份，只有第一次设的生效）。之后建的、连服务器的客户端都带着它；连局域网电脑的不受影响（那边钉指纹）
pub fn set_server_trust_check(check: ServerTrustCheck) {
    let _ = SERVER_TRUST_CHECK.set(check);
}

/// 两道都过才算过：先 `inner`（系统的校验：证书链、有效期、主机名、吊销），再问 `check`。
/// `check` 不点头时回「不认识签发者」，和系统自己不认时是同一个错（手机上看到的都是「证书不受信任」）
#[cfg_attr(not(any(target_os = "ios", target_os = "android")), allow(dead_code))]
struct AlsoAsk {
    inner: Arc<dyn ServerCertVerifier>,
    check: ServerTrustCheck,
}

impl std::fmt::Debug for AlsoAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlsoAsk").field("inner", &self.inner).finish_non_exhaustive()
    }
}

impl ServerCertVerifier for AlsoAsk {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, mid: &[CertificateDer<'_>], name: &ServerName<'_>, ocsp: &[u8], now: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let ok = self.inner.verify_server_cert(end, mid, name, ocsp, now)?;
        let chain: Vec<&[u8]> = std::iter::once(end).chain(mid).map(|c| c.as_ref()).collect();
        let host = name.to_str();
        if !(self.check)(&chain, host.strip_suffix('.').unwrap_or(&host)) {
            tracing::warn!("系统认这张证书，App 自己的规矩不认（多半是用户装的根证书签的）：{host}");
            return Err(rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer));
        }
        Ok(ok)
    }

    fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer<'_>, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[cfg(test)]
mod also_ask_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// 假的「系统校验」：`pass` 决定过不过
    #[derive(Debug)]
    struct Fixed {
        pass: bool,
    }

    impl ServerCertVerifier for Fixed {
        fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
            if self.pass {
                Ok(ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::InvalidCertificate(rustls::CertificateError::Expired))
            }
        }
        fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            vec![SignatureScheme::ED25519]
        }
    }

    fn run(pass: bool, agree: bool) -> (Result<ServerCertVerified, rustls::Error>, usize, Vec<Vec<u8>>, String) {
        let asked = Arc::new(AtomicUsize::new(0));
        let got: Arc<Mutex<(Vec<Vec<u8>>, String)>> = Arc::default();
        let (a2, g2) = (asked.clone(), got.clone());
        let v = AlsoAsk {
            inner: Arc::new(Fixed { pass }),
            check: Arc::new(move |chain, host| {
                a2.fetch_add(1, Ordering::SeqCst);
                *g2.lock().unwrap() = (chain.iter().map(|c| c.to_vec()).collect(), host.to_string());
                agree
            }),
        };
        let (end, mid) = (CertificateDer::from(vec![1u8, 2, 3]), [CertificateDer::from(vec![4u8, 5])]);
        let name = ServerName::try_from("media.example.com.").unwrap();
        let r = v.verify_server_cert(&end, &mid, &name, &[], UnixTime::since_unix_epoch(Duration::from_secs(1_800_000_000)));
        let g = got.lock().unwrap().clone();
        (r, asked.load(Ordering::SeqCst), g.0, g.1)
    }

    /// 系统认、App 也认：过。问的时候给的是整条链（服务器的在前）和去掉末尾那个点的主机名
    #[test]
    fn both_agree_passes() {
        let (r, asked, chain, host) = run(true, true);
        assert!(r.is_ok());
        assert_eq!(asked, 1);
        assert_eq!(chain, vec![vec![1u8, 2, 3], vec![4u8, 5]]);
        assert_eq!(host, "media.example.com");
    }

    /// 系统认、App 不认（用户装的根证书签的）：不过，错是「不认识签发者」，`server_err` 把它说成证书不受信任
    #[test]
    fn the_app_can_say_no() {
        let (r, asked, _, _) = run(true, false);
        assert_eq!(asked, 1);
        let e = r.unwrap_err();
        assert_eq!(e, rustls::Error::InvalidCertificate(rustls::CertificateError::UnknownIssuer));
        assert!(format!("{e:?}").contains("UnknownIssuer"));
    }

    /// 系统不认：原样把系统的错交出去，不去问 App
    #[test]
    fn a_system_failure_is_not_overridden() {
        let (r, asked, _, _) = run(false, true);
        assert_eq!(asked, 0);
        assert_eq!(r.unwrap_err(), rustls::Error::InvalidCertificate(rustls::CertificateError::Expired));
    }
}

/// 测试用的根证书（DER）。只在开了 `test-roots` 的构建里有
#[cfg(feature = "test-roots")]
static TEST_ROOTS: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

/// 让这个进程里之后建的、连服务器的客户端另外信这张根证书（DER）。只给测试用
#[cfg(feature = "test-roots")]
pub fn trust_test_root(der: &[u8]) {
    let mut g = TEST_ROOTS.lock().unwrap();
    if !g.iter().any(|x| x == der) {
        g.push(der.to_vec());
    }
}

/// 连服务器时发请求出错：证书不认说证书不认，连不上、超时是连不上
fn server_err(e: reqwest::Error) -> anyhow::Error {
    // 证书的错在错误链的里面（reqwest → hyper → io → rustls），按调试输出里的字样认
    let text = format!("{e:?}");
    if text.contains("InvalidCertificate") || text.contains("certificate") || text.contains("UnknownIssuer") {
        return local_err(code::CERT_UNTRUSTED, "this phone does not trust the server's certificate");
    }
    if e.is_connect() || e.is_timeout() {
        return local_err(code::UNREACHABLE, &format!("cannot reach the server: {e}"));
    }
    anyhow::Error::new(e)
}

/// 中间那一层（反向代理、Cloudflare、平台）说后面的服务器不在：当成连不上，不当成服务器拒绝了这个请求。
/// 服务器自己在「让手机连接」关着时回的也是 503
fn gateway_status(st: u16) -> bool {
    matches!(st, 502 | 503 | 504 | 520..=524)
}

fn gateway_as_unreachable(e: anyhow::Error) -> anyhow::Error {
    match remote_error(&e) {
        Some(r) if gateway_status(r.status) => local_err(code::UNREACHABLE, &format!("the server is not answering ({})", r.status)),
        _ => e,
    }
}

/// 服务器给的编号能不能当设备编号用（它会进文件路径：封面缓存的目录）：只许字母、数字、`-`、`_`，8 到 64 个
fn id_ok(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// 和服务器配对：拿网页上「设置 › 手机」二维码里的一次性配对值换设备令牌
pub async fn pair_server(link: &ServerLink, phone: &PhoneHello, opts: &ServerOptions) -> Result<ServerCredentials> {
    let origin = proto::server_origin(&link.origin).ok_or_else(|| local_err(code::BAD_LINK, "the server address must be https"))?;
    let http = server_http(opts, Use::Api)?;
    let body = json!({"code": link.code, "name": phone.name, "platform": phone.platform});
    let r = http.post(format!("{origin}/v1/pair")).json(&body).send().await.map_err(server_err)?;
    let st = r.status();
    let v: Value = r.json().await.unwrap_or(Value::Null);
    let not_captae = || local_err(code::NOT_CAPTAE, "this address does not answer like a Captae server that phones can pair with");
    if !st.is_success() {
        // 服务器自己拒绝的带着代码；没有代码的是别的东西在回话（太旧的 Captae 回的是登录页，别的网站回的是它自己的 404）
        let Some(c) = v["code"].as_str() else {
            return Err(if gateway_status(st.as_u16()) { local_err(code::UNREACHABLE, &format!("the server is not answering ({st})")) } else { not_captae() });
        };
        let e = RemoteError { status: st.as_u16(), code: c.to_string(), message: v["error"].as_str().unwrap_or("request failed").to_string(), fail: None, left: v["left"].as_u64().map(|n| n as u32) };
        return Err(gateway_as_unreachable(anyhow::Error::new(e)));
    }
    let p: ServerPaired = serde_json::from_value(v).map_err(|_| not_captae())?;
    if p.token.is_empty() || !id_ok(&p.id) {
        return Err(not_captae());
    }
    let name = if p.name.trim().is_empty() { link.name.clone() } else { p.name.chars().filter(|c| !c.is_control()).take(80).collect() };
    Ok(ServerCredentials { name, id: p.id, origin, token: p.token, device: p.device })
}

impl Client {
    /// 连一台配对过的服务器（不联网）。之后的用法和连电脑一样
    pub fn for_server(creds: ServerCredentials, opts: &ServerOptions) -> Result<Client> {
        let origin = proto::server_origin(&creds.origin).ok_or_else(|| local_err(code::BAD_LINK, "the server address must be https"))?;
        let u = url::Url::parse(&origin)?;
        let host = u.host_str().unwrap_or_default().to_string();
        let port = u.port().unwrap_or(443);
        let (http, dl, ws) = (server_http(opts, Use::Api)?, server_http(opts, Use::Download)?, server_http(opts, Use::Events)?);
        // 里面沿用连电脑时那一份配对信息的样子：`fp` 的位置放服务器的编号，地址只有一个
        let lan = Credentials { name: creds.name, fp: creds.id, hosts: vec![host.clone()], port, token: creds.token, device: creds.device };
        Ok(Client { creds: Mutex::new(lan), host: Mutex::new(host), tls: tls(None), http, dl, server: Some(ServerSide { origin, ws }) })
    }

    /// 连的是自己部署的服务器（不是局域网里的电脑）
    pub fn is_server(&self) -> bool {
        self.server.is_some()
    }

    /// 服务器的实时事件：用同一个 HTTP 客户端发升级请求（证书校验、代理都是它那一套），升级好的连接交给 tungstenite
    async fn ws_upgrade(&self, s: &ServerSide) -> Result<tokio_tungstenite::WebSocketStream<reqwest::Upgraded>> {
        use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};
        use tokio_tungstenite::tungstenite::protocol::Role;
        let key = generate_key();
        let r = s
            .ws
            .get(format!("{}/v1/events", s.origin))
            .bearer_auth(self.token())
            .header("connection", "Upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", &key)
            .send()
            .await
            .map_err(server_err)?;
        let st = r.status().as_u16();
        if st != 101 {
            // 只有服务器自己说「没配对 / 被断开了」才算被撤销；中间那层回的 401、5xx 都只是这次没连上
            let v: Value = r.json().await.unwrap_or(Value::Null);
            let code = v["code"].as_str().unwrap_or("FAILED").to_string();
            return Err(anyhow::Error::new(RemoteError { status: st, code, message: format!("events refused ({st})"), fail: None, left: None }));
        }
        let accept = r.headers().get("sec-websocket-accept").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        if accept != derive_accept_key(key.as_bytes()) {
            return Err(anyhow!("bad websocket accept key"));
        }
        let up = r.upgrade().await.map_err(server_err)?;
        Ok(tokio_tungstenite::WebSocketStream::from_raw_socket(up, Role::Client, None).await)
    }
}
