//! 服务器程序的配置：只靠环境变量（docs/DESIGN.md 第 17 节有完整的表）。

use std::net::SocketAddr;
use std::path::PathBuf;

/// `CAPTAE_RESET_LOGIN`：忘了访问密码、通行密钥和恢复码都丢了时，部署的人用它重来
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// 只清掉访问密码（没有通行密钥的话，这台服务器回到「没人认领」）
    Password,
    /// 通行密钥、恢复码、访问密码、会话、设备令牌全部清掉；素材和设置不动
    All,
}

/// 测试代理时去问的两处（测试里换成本机的假服务）
#[derive(Debug, Clone)]
pub struct ProbeTargets {
    /// 出口 IP 和地点：依次问，第一个答得上来的算数
    pub ip_urls: Vec<String>,
    /// 拿来读一下的 YouTube 公开视频
    pub video_url: String,
}

impl Default for ProbeTargets {
    fn default() -> Self {
        ProbeTargets {
            // ipinfo.io 不带密钥就能问（有每天的次数上限），回 ip / city / country / org；
            // 问不到时退到 Cloudflare 的 /cdn-cgi/trace（只有 ip 和国家代码）
            ip_urls: vec!["https://ipinfo.io/json".into(), "https://www.cloudflare.com/cdn-cgi/trace".into()],
            // YouTube 上的第一条视频「Me at the zoo」（公开，19 秒）
            video_url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    /// 数据目录（`CAPTAE_HOME`，默认 `/data`）：一个卷，里面是 `data/`（库、设置、队列）、`Movies/`、`Music/`、`Pictures/`、`Documents/`
    pub home: PathBuf,
    /// 监听地址（`CAPTAE_LISTEN`；没设时 `0.0.0.0:$PORT`，`PORT` 也没设是 8787）
    pub listen: SocketAddr,
    /// 对外地址（`https://captae.example.com`，没有结尾的斜杠）。None：按每个请求的 Host 判断
    pub origin: Option<String>,
    /// 对外地址是从哪来的（日志里说明）：CAPTAE_ORIGIN / RAILWAY_PUBLIC_DOMAIN / host
    pub origin_from: &'static str,
    /// 预设的认领码（`CAPTAE_SETUP_TOKEN`，16 个字母或数字，横线随意）
    pub setup_token: Option<String>,
    /// 允许访问密码（`CAPTAE_ALLOW_PASSWORD=1`）
    pub allow_password: bool,
    /// 在几层自己的反向代理后面（`CAPTAE_TRUST_PROXY`，默认 0：不信 `X-Forwarded-For`，来源地址就是连接的对端）
    pub trust_proxy: usize,
    /// 界面的静态文件（`CAPTAE_WEB_DIR`；没设时找程序旁边的 `web/`）
    pub web_dir: Option<PathBuf>,
    /// 随镜像带的 ffmpeg、aria2c、deno、yt-dlp 所在的目录（`CAPTAE_SIDECAR_DIR`；没设时从 PATH 里找）
    pub sidecar_dir: Option<PathBuf>,
    /// 上传：单个文件最多多少字节（`CAPTAE_UPLOAD_MAX_MB`，默认 4096）、同时在传的一共最多多少（`CAPTAE_UPLOAD_TOTAL_MB`，默认 8192）
    pub upload_max: u64,
    pub upload_total: u64,
    /// 部署在哪（`CAPTAE_DEPLOY`：docker / railway / cloudflare；没设时有 Railway 的环境变量算 railway，否则 docker）。只决定「怎么更新」写哪一种
    pub deploy: String,
    /// 镜像的名字（`CAPTAE_IMAGE`，镜像构建时写进去），「关于」里显示
    pub image: String,
    pub reset_login: Option<Reset>,
    /// 查新版用的清单（和桌面端应用内更新读的是同一份）
    pub update_url: String,
    pub probe: ProbeTargets,
    /// 订阅多久看一遍到期的（`CAPTAE_SUBS_EVERY_SECS`，默认 600；最小 5）。别的后台间隔照核心库的
    pub subs_every: Option<u64>,
    /// 下完的文件存到哪：本地卷（默认），或者 S3 兼容的对象存储（`CAPTAE_S3_*`，见 [`storage_from_env`]）
    pub storage: captae_core::storage::Config,
    /// 对象存储下，取回临时盘的文件没人用以后留多久（`CAPTAE_SCRATCH_KEEP_SECS`，默认 600）
    pub scratch_keep: u64,
    /// 「忙不忙」那个内部入口的口令（`CAPTAE_INTERNAL_KEY`，至少 16 个字符）。没设就没有这个入口。
    /// 按用量计费的平台上，外面的调度（Cloudflare 的 Durable Object）拿它来问现在能不能让实例睡
    pub internal_key: Option<String>,
    /// 库有别的程序在持续复制（`CAPTAE_DB_REPLICATED=1`，Cloudflare 上的 Litestream）：退出时不自己并预写日志，留给它做最后一次同步
    pub db_replicated: bool,
    /// 收到停止信号以后最多再等多久就退出（`CAPTAE_QUIT_MS`，默认 2500，200 到 10000）
    pub quit_ms: u64,
    /// 从闲变成忙的那一刻去叫一声的地址（`CAPTAE_BUSY_HOOK`，要同时有 `CAPTAE_INTERNAL_KEY`）。按用量计费的平台上，
    /// 外面的调度只在有请求进来以后问一阵「忙不忙」；后台自己开始的活（订阅到点自动下载）要靠这一声让它接着问
    pub busy_hook: Option<String>,
    /// 订阅多久算到期（`CAPTAE_SUBS_DUE_SECS`，最小 60）。测试用：正式的是 6 小时
    pub subs_due: Option<u64>,
    /// 不自动更新下载引擎（`CAPTAE_ENGINE_UPDATE=off`）。磁盘是临时的平台上（Cloudflare）更新下来的引擎留不住，
    /// 每次被叫醒都会重新下一遍；那里靠换镜像来更新
    pub engine_update_off: bool,
    /// 启动脚本记下的几样（`CAPTAE_BOOT_NOTE`，一段 JSON：取回库用了多久……），原样放进「忙不忙」的回答里
    pub boot_note: Option<serde_json::Value>,
    /// 浏览器插件来连接：主人点了「允许」（或「不允许」）以后这个答复留多久（秒）。固定是 [`crate::auth::GRANT_SECS`]，没有环境变量；测试里调短
    pub ext_grant_secs: u64,
}

/// 对象存储的配置（都是环境变量，表在 docs/DESIGN.md 17.2）。设了 `CAPTAE_S3_BUCKET` 就是用对象存储：
/// - 直接用密钥：`CAPTAE_S3_ENDPOINT`、`CAPTAE_S3_ACCESS_KEY_ID`、`CAPTAE_S3_SECRET_ACCESS_KEY`；
/// - 经网关（这个进程里不放密钥）：`CAPTAE_S3_GATEWAY`（一个不验签名的 S3 兼容地址，Cloudflare 上是外面那个 Worker）。
/// 别的：`CAPTAE_S3_REGION`（默认 auto）、`CAPTAE_S3_PREFIX`、`CAPTAE_S3_PATH_STYLE`（默认 1）、`CAPTAE_S3_PUBLIC_ENDPOINT`
/// （浏览器用的地址，和服务器连的不一样时才设）、`CAPTAE_S3_PROVIDER`（界面上写的名字）、`CAPTAE_S3_PART_MB`（默认 32，5 到 512）、
/// `CAPTAE_S3_URL_TTL_SECS`（限时地址的有效期，默认 21600）
pub fn storage_from_env(val: &dyn Fn(&str) -> Option<String>) -> anyhow::Result<captae_core::storage::Config> {
    use captae_core::storage::{Config as Storage, S3Config};
    let Some(bucket) = val("CAPTAE_S3_BUCKET") else {
        for k in ["CAPTAE_S3_ENDPOINT", "CAPTAE_S3_GATEWAY", "CAPTAE_S3_ACCESS_KEY_ID"] {
            if val(k).is_some() {
                anyhow::bail!("设了 {k} 但没有设 CAPTAE_S3_BUCKET（桶名）：要用对象存储的话两样都要有");
            }
        }
        return Ok(Storage::Local);
    };
    let gateway = val("CAPTAE_S3_GATEWAY");
    let endpoint = match (&gateway, val("CAPTAE_S3_ENDPOINT")) {
        (Some(_), Some(_)) => anyhow::bail!("CAPTAE_S3_GATEWAY 和 CAPTAE_S3_ENDPOINT 只设一个：经网关，或者直接用密钥"),
        (Some(g), None) => g.clone(),
        (None, Some(e)) => e,
        (None, None) => anyhow::bail!("用对象存储要设 CAPTAE_S3_ENDPOINT（它的接口地址，比如 https://<账号>.r2.cloudflarestorage.com），或者 CAPTAE_S3_GATEWAY"),
    };
    let num = |k: &str, default: u64| -> anyhow::Result<u64> {
        match val(k) {
            Some(v) => v.parse::<u64>().map_err(|_| anyhow::anyhow!("{k} 要是数字，现在是 {v}")),
            None => Ok(default),
        }
    };
    let is_gateway = gateway.is_some();
    let cfg = S3Config {
        public_endpoint: match val("CAPTAE_S3_PUBLIC_ENDPOINT") {
            Some(v) => Some(normalize_origin(&v).ok_or_else(|| anyhow::anyhow!("CAPTAE_S3_PUBLIC_ENDPOINT 要写成 https://主机 或 http://主机:端口，现在是 {v}"))?),
            None => None,
        },
        provider: val("CAPTAE_S3_PROVIDER").unwrap_or_else(|| S3Config::guess_provider(&endpoint, is_gateway)),
        endpoint,
        bucket,
        region: val("CAPTAE_S3_REGION").unwrap_or_else(|| "auto".into()),
        prefix: val("CAPTAE_S3_PREFIX").map(|p| p.trim_matches('/').to_string()).unwrap_or_default(),
        path_style: !matches!(val("CAPTAE_S3_PATH_STYLE").as_deref(), Some("0" | "false" | "no" | "off")),
        access_key: val("CAPTAE_S3_ACCESS_KEY_ID").unwrap_or_default(),
        secret_key: val("CAPTAE_S3_SECRET_ACCESS_KEY").unwrap_or_default(),
        gateway: is_gateway,
        part_size: num("CAPTAE_S3_PART_MB", 32)?.clamp(5, 512) << 20,
        url_ttl: num("CAPTAE_S3_URL_TTL_SECS", 21_600)?.clamp(60, 604_800),
    };
    // 地址、密钥缺不缺在这里就核对（建一次客户端），配错了启动时就说
    captae_core::storage::s3::Client::new(cfg.clone())?;
    Ok(Storage::S3(cfg))
}

pub const UPDATE_URL: &str = "https://github.com/sol1560/Captae/releases/latest/download/latest.json";

fn on(v: Option<String>) -> bool {
    matches!(v.as_deref().map(str::trim), Some("1" | "true" | "yes" | "on"))
}

/// 认领码、恢复码比较前的规整：只留字母和数字，转成大写
pub fn normalize_code(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect()
}

/// `https://Captae.Example.com/` → `https://captae.example.com`；不是 http(s) 的、没有主机名的不要
pub fn normalize_origin(s: &str) -> Option<String> {
    let u = url::Url::parse(s.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return None;
    }
    Some(u.origin().ascii_serialization())
}

impl Config {
    /// 从环境变量读。`get` 传 `|k| std::env::var(k).ok()`；写成这样是为了测试里不用改进程的环境变量
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> anyhow::Result<Config> {
        let val = |k: &str| get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let home = PathBuf::from(val("CAPTAE_HOME").unwrap_or_else(|| "/data".into()));
        let listen: SocketAddr = match val("CAPTAE_LISTEN") {
            Some(v) => v.parse().map_err(|_| anyhow::anyhow!("CAPTAE_LISTEN 要写成 地址:端口（比如 0.0.0.0:8787），现在是 {v}"))?,
            None => {
                let port: u16 = match val("PORT") {
                    Some(p) => p.parse().map_err(|_| anyhow::anyhow!("PORT 要是端口号，现在是 {p}"))?,
                    None => 8787,
                };
                SocketAddr::from(([0, 0, 0, 0], port))
            }
        };
        let (origin, origin_from) = match val("CAPTAE_ORIGIN") {
            Some(v) => (Some(normalize_origin(&v).ok_or_else(|| anyhow::anyhow!("CAPTAE_ORIGIN 要写成 https://域名 或 http://地址:端口，现在是 {v}"))?), "CAPTAE_ORIGIN"),
            None => match val("RAILWAY_PUBLIC_DOMAIN").and_then(|d| normalize_origin(&format!("https://{d}"))) {
                Some(o) => (Some(o), "RAILWAY_PUBLIC_DOMAIN"),
                None => (None, "host"),
            },
        };
        let setup_token = val("CAPTAE_SETUP_TOKEN").and_then(|t| {
            let n = normalize_code(&t);
            if n.len() == 16 {
                Some(n)
            } else {
                tracing::error!("CAPTAE_SETUP_TOKEN 要是 16 个字母或数字（中间的横线随意），现在这个不能用，改用日志里打出来的认领码");
                None
            }
        });
        let trust_proxy = match val("CAPTAE_TRUST_PROXY").as_deref() {
            None | Some("0" | "false" | "no" | "off") => 0,
            Some("true" | "yes" | "on") => 1,
            Some(n) => n.parse().map_err(|_| anyhow::anyhow!("CAPTAE_TRUST_PROXY 要写前面有几层自己的反向代理（1、2……），现在是 {n}"))?,
        };
        let mb = |k: &str, default: u64| -> anyhow::Result<u64> {
            match val(k) {
                Some(v) => Ok(v.parse::<u64>().map_err(|_| anyhow::anyhow!("{k} 要是数字（MB），现在是 {v}"))?.max(1) * 1024 * 1024),
                None => Ok(default * 1024 * 1024),
            }
        };
        let web_dir = val("CAPTAE_WEB_DIR").map(PathBuf::from).or_else(|| {
            let d = std::env::current_exe().ok()?.parent()?.join("web");
            d.is_dir().then_some(d)
        });
        let deploy = match val("CAPTAE_DEPLOY").map(|d| d.to_ascii_lowercase()) {
            Some(d) if matches!(d.as_str(), "docker" | "railway" | "cloudflare") => d,
            _ if val("RAILWAY_ENVIRONMENT").is_some() || val("RAILWAY_PUBLIC_DOMAIN").is_some() => "railway".into(),
            _ => "docker".into(),
        };
        let reset_login = match val("CAPTAE_RESET_LOGIN").map(|v| v.to_ascii_lowercase()).as_deref() {
            None => None,
            Some("password") => Some(Reset::Password),
            Some("all") => Some(Reset::All),
            Some(v) => anyhow::bail!("CAPTAE_RESET_LOGIN 只认 password 或 all，现在是 {v}"),
        };
        Ok(Config {
            home,
            listen,
            origin,
            origin_from,
            setup_token,
            allow_password: on(val("CAPTAE_ALLOW_PASSWORD")),
            trust_proxy,
            web_dir,
            sidecar_dir: val("CAPTAE_SIDECAR_DIR").map(PathBuf::from),
            upload_max: mb("CAPTAE_UPLOAD_MAX_MB", 4096)?,
            upload_total: mb("CAPTAE_UPLOAD_TOTAL_MB", 8192)?,
            deploy,
            image: val("CAPTAE_IMAGE").unwrap_or_default(),
            reset_login,
            update_url: UPDATE_URL.into(),
            probe: ProbeTargets::default(),
            subs_every: val("CAPTAE_SUBS_EVERY_SECS").and_then(|v| v.parse::<u64>().ok()).map(|n| n.max(5)),
            storage: storage_from_env(&val)?,
            scratch_keep: val("CAPTAE_SCRATCH_KEEP_SECS").and_then(|v| v.parse::<u64>().ok()).unwrap_or(600).clamp(5, 86_400),
            internal_key: match val("CAPTAE_INTERNAL_KEY") {
                Some(k) if k.len() >= 16 => Some(k),
                Some(_) => {
                    tracing::error!("CAPTAE_INTERNAL_KEY 至少要 16 个字符，现在这个不能用：「忙不忙」的内部入口没有打开");
                    None
                }
                None => None,
            },
            db_replicated: on(val("CAPTAE_DB_REPLICATED")),
            quit_ms: val("CAPTAE_QUIT_MS").and_then(|v| v.parse::<u64>().ok()).unwrap_or(2500).clamp(200, 10_000),
            busy_hook: match val("CAPTAE_BUSY_HOOK") {
                Some(u) if url::Url::parse(&u).is_ok_and(|x| matches!(x.scheme(), "http" | "https")) => Some(u),
                Some(u) => anyhow::bail!("CAPTAE_BUSY_HOOK 要是一个 http(s) 地址，现在是 {u}"),
                None => None,
            },
            subs_due: val("CAPTAE_SUBS_DUE_SECS").and_then(|v| v.parse::<u64>().ok()).map(|n| n.max(60)),
            engine_update_off: matches!(val("CAPTAE_ENGINE_UPDATE").map(|v| v.to_ascii_lowercase()).as_deref(), Some("off" | "0" | "false" | "no")),
            boot_note: val("CAPTAE_BOOT_NOTE").filter(|v| v.len() <= 2000).and_then(|v| serde_json::from_str(&v).ok()),
            ext_grant_secs: crate::auth::GRANT_SECS,
        })
    }
}
