//! 登录：认领码 → 通行密钥（或访问密码）→ 会话；恢复码；给浏览器插件的设备令牌。
//!
//! 只有一个主人。状态都在素材库那个 SQLite 文件里（`server_` 开头的表，建表在核心库 `library.rs`）：
//! - `server_kv`：认领码（还没人认领时）、主人的编号、访问密码的哈希；
//! - `server_passkeys`：通行密钥（webauthn-rs 的 `Passkey`，里面只有公钥）和它注册时的域名；
//! - `server_recovery`：恢复码的哈希（argon2id）；
//! - `server_sessions`、`server_devices`：会话、设备令牌，只存令牌的 SHA-256。
//!
//! 流程和规矩：
//! - **认领码**：没有主人时启动打一行 `CAPTAE_CLAIM_CODE=XXXX-XXXX-XXXX-XXXX`（也认 `CAPTAE_SETUP_TOKEN`）。输对了给这个浏览器一张
//!   30 分钟的「正在设置」的票（Cookie `captae_setup`），拿着票才能建第一把通行密钥、设访问密码；建好那一刻认领码作废。
//!   输错 10 次换一个新的（打在日志里）。有了主人以后重启不再打。
//! - **通行密钥**：`webauthn-rs`。域名（RP ID）是对外地址的主机名；对外地址是 IP 时没有这一套（`webauthn_for` 回 None），只给访问密码那条路。
//!   第一把建成时给 8 个恢复码，只显示这一次。
//! - **访问密码**：`CAPTAE_ALLOW_PASSWORD=1` 才有，argon2id，至少 12 位。没有恢复码；忘了用 `CAPTAE_RESET_LOGIN` 重来。
//! - **会话**：Cookie `captae_session`，HttpOnly、SameSite=Strict、30 天，对外地址是 https 时加 Secure。
//! - **设备令牌**：主人在页面上点「允许」以后发给浏览器插件，只能调 `/ext/v1/*` 那几个地址（见 `ext.rs`）。
//!   批准页和插件面板两边显示同一个配对码（[`crate::ext::pair_code`]，从挑战值算的），主人核对一样了再点；点了「不允许」插件那头马上知道。

use crate::config::{normalize_code, Config, Reset};
use crate::limit::{Gate, Limiter};
use argon2::Argon2;
use captae_core::library::rusqlite::{params, OptionalExtension};
use captae_core::{tr, Core};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use webauthn_rs::prelude::*;

pub const COOKIE: &str = "captae_session";
pub const SETUP_COOKIE: &str = "captae_setup";
/// 会话有效期：30 天
const SESSION_SECS: i64 = 30 * 24 * 3600;
/// 认领以后多久之内要把通行密钥（或访问密码）设好
const SETUP_SECS: i64 = 30 * 60;
/// 通行密钥的注册、登录从开始到完成最多多久
const CEREMONY: Duration = Duration::from_secs(300);
/// 认领码输错几次就换一个新的
pub const CLAIM_MAX_WRONG: u32 = 10;
pub const RECOVERY_COUNT: usize = 8;
pub const PASSWORD_MIN: usize = 12;
const PASSWORD_MAX: usize = 256;
/// 插件来连接：主人点了「允许」以后，插件多久之内要来取令牌（秒）。实际用的是 `Config::ext_grant_secs`，测试里会调短
pub const GRANT_SECS: u64 = 600;
/// 会话、设备的「上次用」多久往库里记一次
const TOUCH_EVERY: i64 = 60;
/// 认领码、恢复码用的字母表：去掉了容易看错的 0 O 1 I
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// 没做成的原因：给页面的代码、状态码、一句话，可能带「还能试几次」「等多少秒」
#[derive(Debug, Clone, PartialEq)]
pub struct Deny {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
    pub left: Option<u32>,
    pub wait: Option<u64>,
}

impl Deny {
    fn new(status: u16, code: &'static str, message: String) -> Deny {
        Deny { status, code, message, left: None, wait: None }
    }
    pub fn locked(wait: u64) -> Deny {
        Deny { wait: Some(wait), ..Deny::new(429, "LOCKED", tr!("试的次数太多了，{n} 秒后再试", n = wait)) }
    }
    fn claimed() -> Deny {
        Deny::new(409, "CLAIMED", tr!("这台 Captae 已经有主人了，请直接登录"))
    }
    fn expired() -> Deny {
        Deny::new(410, "EXPIRED", tr!("这一步等得太久，已经过期了，重新来一次"))
    }
    fn no_passkeys() -> Deny {
        Deny::new(409, "NO_PASSKEYS", tr!("这个地址用不了通行密钥（要 https 的域名或者 localhost）"))
    }
    pub fn internal(e: impl std::fmt::Display) -> Deny {
        tracing::error!("登录这一块出错了：{e}");
        Deny::new(500, "INTERNAL", tr!("服务器出了点问题，看一下它的日志"))
    }
    pub fn json(&self) -> Value {
        let mut v = json!({"code": self.code, "message": self.message});
        if let Some(l) = self.left {
            v["left"] = l.into();
        }
        if let Some(w) = self.wait {
            v["wait"] = w.into();
        }
        v
    }
}

impl From<anyhow::Error> for Deny {
    fn from(e: anyhow::Error) -> Deny {
        Deny::internal(format!("{e:#}"))
    }
}

type Res<T> = Result<T, Deny>;

/// 一个会话（内存里的那一份；库里只有令牌的哈希）
#[derive(Debug, Clone)]
pub struct Session {
    /// passkey / recovery / password
    pub via: String,
    /// 这次登录用的是哪一把通行密钥
    pub passkey_id: Option<String>,
    pub expires_at: i64,
    last_seen: i64,
}

/// 一台拿着设备令牌的设备（浏览器插件）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    #[serde(skip)]
    pub scope: String,
    pub browser: String,
    pub os: String,
    pub version: String,
    pub added_at: i64,
    pub last_seen: Option<i64>,
}

impl Device {
    /// 给人看的名字（cookies 是谁交的）
    pub fn label(&self) -> String {
        tr!("{os} 上的 {browser}", os = self.os, browser = self.browser)
    }
}

struct Reg {
    st: PasskeyRegistration,
    at: Instant,
    rp_id: String,
    /// 第一把（认领时建的）
    first: bool,
}

struct Grant {
    browser: String,
    os: String,
    version: String,
    at: Instant,
}

struct Inner {
    sessions: HashMap<String, Session>,
    /// 令牌的哈希 → 设备
    devices: HashMap<String, Device>,
    /// 现在有效的认领码（规整过的 16 位）。有主人以后是 None
    claim: Option<String>,
    claim_wrong: u32,
    /// 「正在设置」的票：哈希 → 过期时间（秒）
    setups: HashMap<String, i64>,
    reg: HashMap<String, Reg>,
    /// 正在用通行密钥登录的：票 → 状态和域名
    login: HashMap<String, Ticket<(PasskeyAuthentication, String)>>,
    /// 对外地址 → 这个地址的通行密钥配置（IP 这类建不了的是 None）
    webauthn: HashMap<String, Option<Arc<Webauthn>>>,
    /// 等插件来取令牌的许可：挑战值（验证值的 SHA-256）→ 是哪个浏览器
    grants: HashMap<String, Grant>,
    /// 刚发出去的设备令牌：挑战值 →（回给插件的那一份，什么时候发的）。只留一分钟：插件没收到回话（网断了一下）再拿同一个验证值来问时回同一份。
    /// 不留的话许可一取就没了，令牌发了插件却没拿到，它只能一直问到过期，服务器上还多一个没人用的设备
    issued: HashMap<String, (Value, Instant)>,
    /// 主人点了「不允许」的挑战值 → 什么时候点的。插件来取令牌时告诉它一声，它就不用等到超时
    denied: HashMap<String, Instant>,
}

/// 不登录就能要到的票，记着是哪个来源要的
struct Ticket<T> {
    what: T,
    at: Instant,
    ip: IpAddr,
}

/// 一个来源（IPv6 按前 64 位）最多同时有几张没用掉的登录票；所有来源一共几张
const TICKETS_PER_SOURCE: usize = 300;
const TICKETS: usize = 5000;

/// 来源所在的网段：IPv4 就是它自己，IPv6 取前 48 位（分给一个用户的最多常常是这么一段）
fn net_of(ip: IpAddr) -> u128 {
    match ip.to_canonical() {
        IpAddr::V4(v) => u32::from(v) as u128,
        IpAddr::V6(v) => u128::from(v) >> 80 << 80,
    }
}

/// 放一张新票之前腾地方：过期的丢掉；这个来源的到顶了丢**它自己**最早的；总数到顶了丢占得最多的那个网段里最早的。
/// 原来不分来源、满了就丢最早的一半：不登录的人一直要票，主人点了指纹那几秒里票就没了，怎么都登录不上（2026-12-08 安全扫描 F2）
fn make_room<T>(all: &mut HashMap<String, Ticket<T>>, ip: IpAddr) {
    all.retain(|_, t| t.at.elapsed() < CEREMONY);
    let drop_oldest = |all: &mut HashMap<String, Ticket<T>>, of: &dyn Fn(IpAddr) -> bool| {
        let k = all.iter().filter(|(_, t)| of(t.ip)).min_by_key(|(_, t)| t.at).map(|(k, _)| k.clone());
        k.is_some_and(|k| all.remove(&k).is_some())
    };
    let me = crate::limit::ip_key(ip);
    if all.values().filter(|t| crate::limit::ip_key(t.ip) == me).count() >= TICKETS_PER_SOURCE {
        drop_oldest(all, &|x| crate::limit::ip_key(x) == me);
    }
    if all.len() >= TICKETS {
        let mut n: HashMap<u128, usize> = HashMap::new();
        all.values().for_each(|t| *n.entry(net_of(t.ip)).or_default() += 1);
        if let Some((most, _)) = n.into_iter().max_by_key(|x| x.1) {
            drop_oldest(all, &|x| net_of(x) == most);
        }
    }
}

pub struct Auth {
    core: Core,
    cfg: Arc<Config>,
    pub limiter: Limiter,
    inner: Mutex<Inner>,
    /// 恢复码、访问密码这两个要算 argon2 的入口一次只验一个：「看锁没锁 → 验 → 记失败」中间不许别的请求插进来。
    /// 不然同时到的一批请求都能过「看锁没锁」那一步（失败要验完才记），限速对并发不成立，
    /// 而且每个请求各占 19 MiB，不登录就能把小内存的容器顶爆
    verify_gate: Mutex<()>,
}

fn now() -> i64 {
    captae_core::util::now_ms() / 1000
}

fn now_ms() -> i64 {
    captae_core::util::now_ms()
}

fn random_bytes<const N: usize>() -> [u8; N] {
    use rand::RngCore;
    let mut b = [0u8; N];
    rand::rng().fill_bytes(&mut b);
    b
}

fn random_token() -> String {
    hex::encode(random_bytes::<32>())
}

fn random_code(n: usize) -> String {
    use rand::Rng;
    let mut r = rand::rng();
    (0..n).map(|_| ALPHABET[r.random_range(0..ALPHABET.len())] as char).collect()
}

/// `ABCDEFGHJKLMNPQR` → `ABCD-EFGH-JKLM-NPQR`
pub fn group(s: &str, n: usize) -> String {
    s.as_bytes().chunks(n).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

pub fn sha(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// 比较两段字节，用的时间只和长度有关
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |x, (p, q)| x | (p ^ q)) == 0
}

/// argon2id（默认参数：19 MiB、2 轮），出 32 个字节
fn argon(secret: &[u8], salt: &[u8]) -> anyhow::Result<[u8; 32]> {
    let mut out = [0u8; 32];
    Argon2::default().hash_password_into(secret, salt, &mut out).map_err(|e| anyhow::anyhow!("argon2：{e}"))?;
    Ok(out)
}

/// 存下来的样子：`argon2id$<盐的十六进制>$<哈希的十六进制>`
fn hash_secret(secret: &str, salt: &[u8]) -> anyhow::Result<String> {
    Ok(format!("argon2id${}${}", hex::encode(salt), hex::encode(argon(secret.as_bytes(), salt)?)))
}

fn salt_of(stored: &str) -> Option<Vec<u8>> {
    let mut p = stored.split('$');
    (p.next()? == "argon2id").then_some(())?;
    hex::decode(p.next()?).ok()
}

fn verify_secret(secret: &str, stored: &str) -> bool {
    let Some(salt) = salt_of(stored) else { return false };
    hash_secret(secret, &salt).is_ok_and(|h| same(h.as_bytes(), stored.as_bytes()))
}

/// 请求里的 Cookie
pub fn cookie(h: &axum::http::HeaderMap, name: &str) -> Option<String> {
    h.get_all(axum::http::header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

impl Auth {
    pub fn open(core: &Core, cfg: Arc<Config>) -> anyhow::Result<Auth> {
        let limiter = Limiter::load(core);
        let a = Auth {
            core: core.clone(),
            cfg,
            limiter,
            inner: Mutex::new(Inner {
                sessions: HashMap::new(),
                devices: HashMap::new(),
                claim: None,
                claim_wrong: 0,
                setups: HashMap::new(),
                reg: HashMap::new(),
                login: HashMap::new(),
                webauthn: HashMap::new(),
                grants: HashMap::new(),
                issued: HashMap::new(),
                denied: HashMap::new(),
            }),
            verify_gate: Mutex::new(()),
        };
        if let Some(r) = a.cfg.reset_login {
            a.reset(r)?;
        }
        let t = now();
        let (sessions, devices) = a.db(|db| {
            db.execute("DELETE FROM server_sessions WHERE expires_at <= ?1", [t])?;
            let mut st = db.prepare("SELECT hash, via, passkey_id, expires_at, last_seen FROM server_sessions")?;
            let sessions: HashMap<String, Session> = st.query_map([], |r| Ok((r.get(0)?, Session { via: r.get(1)?, passkey_id: r.get(2)?, expires_at: r.get(3)?, last_seen: r.get(4)? })))?.filter_map(Result::ok).collect();
            // 范围 phone 的是手机，归 `phone.rs` 管（它们到不了 `/ext/`，也不出现在插件的列表里）
            let mut st = db.prepare("SELECT hash, id, scope, browser, os, version, created_at, last_seen FROM server_devices WHERE scope <> 'phone'")?;
            let devices: HashMap<String, Device> = st
                .query_map([], |r| Ok((r.get(0)?, Device { id: r.get(1)?, scope: r.get(2)?, browser: r.get(3)?, os: r.get(4)?, version: r.get(5)?, added_at: r.get(6)?, last_seen: r.get(7)? })))?
                .filter_map(Result::ok)
                .collect();
            Ok((sessions, devices))
        })?;
        {
            let mut g = a.inner.lock().unwrap();
            g.sessions = sessions;
            g.devices = devices;
        }
        a.init_claim()?;
        Ok(a)
    }

    fn db<T>(&self, f: impl FnOnce(&captae_core::library::rusqlite::Connection) -> anyhow::Result<T>) -> anyhow::Result<T> {
        self.core.lib.server_db(f)
    }

    fn kv(&self, key: &str) -> Option<String> {
        self.db(|db| Ok(db.query_row("SELECT value FROM server_kv WHERE key = ?1", [key], |r| r.get(0)).optional()?)).ok().flatten()
    }

    fn kv_set(&self, key: &str, value: &str) -> anyhow::Result<()> {
        self.db(|db| {
            db.execute("INSERT OR REPLACE INTO server_kv(key, value) VALUES (?1, ?2)", params![key, value])?;
            Ok(())
        })
    }

    fn kv_del(&self, key: &str) {
        let _ = self.db(|db| {
            db.execute("DELETE FROM server_kv WHERE key = ?1", [key])?;
            Ok(())
        });
    }

    /// 别的模块（状态、查新版）也往这张表里记零散的东西
    pub fn note(&self, key: &str) -> Option<String> {
        self.kv(key)
    }
    pub fn set_note(&self, key: &str, value: &str) {
        if let Err(e) = self.kv_set(key, value) {
            tracing::warn!("没记下 {key}：{e:#}");
        }
    }

    // ------------------------------------------------------------------ 有没有主人

    fn passkey_count(&self) -> usize {
        self.db(|db| Ok(db.query_row("SELECT COUNT(*) FROM server_passkeys", [], |r| r.get::<_, i64>(0))? as usize)).unwrap_or(0)
    }

    pub fn has_password(&self) -> bool {
        self.kv("password").is_some()
    }

    /// 有没有主人：设过通行密钥，或者设过访问密码
    pub fn owned(&self) -> bool {
        self.passkey_count() > 0 || self.has_password()
    }

    /// 界面上写的登录方式
    pub fn method(&self) -> &'static str {
        if self.passkey_count() == 0 && self.has_password() {
            "password"
        } else {
            "passkey"
        }
    }

    fn reset(&self, r: Reset) -> anyhow::Result<()> {
        self.db(|db| {
            match r {
                Reset::Password => {
                    db.execute("DELETE FROM server_kv WHERE key = 'password'", [])?;
                    db.execute("DELETE FROM server_sessions WHERE via = 'password'", [])?;
                }
                Reset::All => {
                    db.execute_batch("DELETE FROM server_passkeys; DELETE FROM server_recovery; DELETE FROM server_sessions; DELETE FROM server_devices; DELETE FROM server_limits; DELETE FROM server_kv WHERE key IN ('password', 'owner_id', 'claim_code', 'claim_wrong', 'claim_burned');")?;
                }
            }
            Ok(())
        })?;
        tracing::warn!(
            "CAPTAE_RESET_LOGIN：{}。素材和设置没动。记得把这个环境变量去掉，不然每次启动都会再清一遍",
            match r {
                Reset::Password => "访问密码清掉了",
                Reset::All => "通行密钥、恢复码、访问密码、会话、设备令牌都清掉了",
            }
        );
        Ok(())
    }

    // ------------------------------------------------------------------ 认领码

    fn init_claim(&self) -> anyhow::Result<()> {
        if self.owned() {
            self.kv_del("claim_code");
            self.kv_del("claim_wrong");
            if self.passkey_count() == 0 && !self.cfg.allow_password {
                tracing::error!("这台服务器只设过访问密码，而 CAPTAE_ALLOW_PASSWORD 现在没开：没有人登录得了。把它设回 1，或者用 CAPTAE_RESET_LOGIN=password 重新认领");
            }
            return Ok(());
        }
        // 预设的认领码被试错换掉过（换的时候记了它的哈希）就不再认它
        let preset = self.cfg.setup_token.clone().filter(|t| self.kv("claim_burned").as_deref() != Some(sha(t).as_str()));
        let code = match preset {
            Some(t) => t,
            None => match self.kv("claim_code").filter(|c| c.len() == 16) {
                // 上次启动生成的还没用掉：接着用（平台重启了容器，日志里早先那一行还作数）
                Some(c) if self.cfg.setup_token.is_none() || self.kv("claim_burned").is_some() => c,
                _ => random_code(16),
            },
        };
        self.kv_set("claim_code", &code)?;
        let wrong = self.kv("claim_wrong").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut g = self.inner.lock().unwrap();
        g.claim = Some(code);
        g.claim_wrong = wrong;
        Ok(())
    }

    /// 启动时在日志里说认领码（还没有主人时）。自己生成的单独打一行，方便 `docker logs | grep CAPTAE_CLAIM_CODE`；
    /// 部署的人预设的（`CAPTAE_SETUP_TOKEN`）不把值打出来
    pub fn announce(&self) {
        let Some(code) = self.inner.lock().unwrap().claim.clone() else { return };
        if self.cfg.setup_token.as_deref() == Some(code.as_str()) {
            tracing::info!("这台 Captae 还没有主人。第一次打开时输入你设的 CAPTAE_SETUP_TOKEN（设好以后作废）");
        } else {
            println!("CAPTAE_CLAIM_CODE={}", group(&code, 4));
            tracing::info!("这台 Captae 还没有主人。第一次打开时输入上面这一行的认领码（设好以后作废）");
        }
    }

    /// 现在的认领码（测试用）
    pub fn claim_code(&self) -> Option<String> {
        self.inner.lock().unwrap().claim.as_deref().map(|c| group(c, 4))
    }

    /// 还能试几次
    pub fn claim_left(&self) -> u32 {
        CLAIM_MAX_WRONG.saturating_sub(self.inner.lock().unwrap().claim_wrong)
    }

    /// 输认领码。对了回「正在设置」的票的 Set-Cookie
    pub fn claim(&self, code: &str, ip: IpAddr, secure: bool) -> Res<String> {
        if self.owned() {
            return Err(Deny::claimed());
        }
        self.limiter.check(Gate::Claim, ip).map_err(Deny::locked)?;
        let mut g = self.inner.lock().unwrap();
        let Some(right) = g.claim.clone() else { return Err(Deny::claimed()) };
        if !same(normalize_code(code).as_bytes(), right.as_bytes()) {
            g.claim_wrong += 1;
            let mut left = CLAIM_MAX_WRONG.saturating_sub(g.claim_wrong);
            if left == 0 {
                let fresh = random_code(16);
                // 预设的那个被试错换掉了：记下来，重启以后也不再认它
                if self.cfg.setup_token.as_deref() == Some(right.as_str()) {
                    let _ = self.kv_set("claim_burned", &sha(&right));
                }
                println!("CAPTAE_CLAIM_CODE={}", group(&fresh, 4));
                tracing::warn!("认领码输错了 {CLAIM_MAX_WRONG} 次，换了一个新的（上面这一行），原来的作废");
                let _ = self.kv_set("claim_code", &fresh);
                g.claim = Some(fresh);
                g.claim_wrong = 0;
                left = CLAIM_MAX_WRONG;
            }
            let _ = self.kv_set("claim_wrong", &g.claim_wrong.to_string());
            drop(g);
            let wait = self.limiter.fail(Gate::Claim, ip);
            return Err(Deny { left: Some(left), wait, ..Deny::new(403, "CLAIM_WRONG", tr!("认领码不对")) });
        }
        let t = random_token();
        let n = now();
        g.setups.retain(|_, exp| *exp > n);
        g.setups.insert(sha(&t), n + SETUP_SECS);
        drop(g);
        self.limiter.pass(Gate::Claim, ip);
        Ok(format!("{SETUP_COOKIE}={t}; Path=/; Max-Age={SETUP_SECS}; HttpOnly; SameSite=Strict{}", if secure { "; Secure" } else { "" }))
    }

    /// 这个浏览器是不是刚输对过认领码（拿着没过期的票），而且还没有主人
    pub fn setting_up(&self, h: &axum::http::HeaderMap) -> bool {
        let Some(t) = cookie(h, SETUP_COOKIE) else { return false };
        let ok = self.inner.lock().unwrap().setups.get(&sha(&t)).is_some_and(|exp| *exp > now());
        ok && !self.owned()
    }

    /// 有主人了：认领码、所有「正在设置」的票作废
    fn close_claim(&self) {
        let mut g = self.inner.lock().unwrap();
        g.claim = None;
        g.claim_wrong = 0;
        g.setups.clear();
        g.reg.retain(|_, r| !r.first);
        drop(g);
        self.kv_del("claim_code");
        self.kv_del("claim_wrong");
        tracing::info!("这台 Captae 有主人了，认领码作废");
    }

    // ------------------------------------------------------------------ 通行密钥

    /// 这个对外地址的通行密钥配置。地址是 IP 这类不能当域名的（`webauthn-rs` 会说配置无效）回 None：这种地址下只有访问密码那条路
    pub fn webauthn_for(&self, origin: &str) -> Option<(Arc<Webauthn>, String)> {
        let url = Url::parse(origin).ok()?;
        let rp_id = url.host_str()?.to_string();
        let mut g = self.inner.lock().unwrap();
        if g.webauthn.len() > 64 {
            g.webauthn.clear();
        }
        let w = g.webauthn.entry(origin.to_string()).or_insert_with(|| {
            // IP 不能当通行密钥的域名（浏览器那头也不认）。webauthn-rs 对 IPv4 会报配置无效，这里先自己判断，IPv6 也一样处理
            if matches!(url.host(), Some(url::Host::Ipv4(_) | url::Host::Ipv6(_))) {
                return None;
            }
            match WebauthnBuilder::new(&rp_id, &url).and_then(|b| b.rp_name("Captae").build()) {
                Ok(w) => Some(Arc::new(w)),
                Err(e) => {
                    tracing::info!("{origin} 这个地址用不了通行密钥（{e}），这个地址下只给访问密码那条路");
                    None
                }
            }
        });
        w.clone().map(|w| (w, rp_id))
    }

    fn load_passkeys(&self, rp_id: Option<&str>) -> anyhow::Result<Vec<(String, Passkey)>> {
        self.db(|db| {
            let mut st = db.prepare("SELECT id, data, rp_id FROM server_passkeys ORDER BY added_at")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.filter_map(Result::ok);
            Ok(rows.filter(|(_, _, rp)| rp_id.is_none_or(|x| x == rp)).filter_map(|(id, data, _)| serde_json::from_str::<Passkey>(&data).ok().map(|p| (id, p))).collect())
        })
    }

    /// 这个地址下有没有能用的通行密钥
    pub fn has_passkey_at(&self, origin: &str) -> bool {
        match self.webauthn_for(origin) {
            Some((_, rp)) => self.load_passkeys(Some(&rp)).map(|v| !v.is_empty()).unwrap_or(false),
            None => false,
        }
    }

    fn owner_id(&self) -> anyhow::Result<Uuid> {
        if let Some(u) = self.kv("owner_id").and_then(|v| Uuid::parse_str(&v).ok()) {
            return Ok(u);
        }
        let u = Uuid::new_v4();
        self.kv_set("owner_id", &u.to_string())?;
        Ok(u)
    }

    /// 开始建一把通行密钥：回 `{ticket, options}`，`options` 原样交给浏览器的 `PublicKeyCredential.parseCreationOptionsFromJSON`。
    /// `first`：认领时建第一把（调用方已经核对过「正在设置」的票）；否则是登录着的主人再加一把
    pub fn passkey_start(&self, origin: &str, first: bool) -> Res<Value> {
        if first && self.owned() {
            return Err(Deny::claimed());
        }
        let (w, rp_id) = self.webauthn_for(origin).ok_or_else(Deny::no_passkeys)?;
        let uid = self.owner_id()?;
        // 已经有的不让同一个认证器再建一把
        let exclude: Vec<CredentialID> = self.load_passkeys(Some(&rp_id))?.iter().map(|(_, p)| p.cred_id().clone()).collect();
        let (options, st) = w.start_passkey_registration(uid, "owner", "Captae", (!exclude.is_empty()).then_some(exclude)).map_err(Deny::internal)?;
        let ticket = hex::encode(random_bytes::<16>());
        let mut g = self.inner.lock().unwrap();
        g.reg.retain(|_, r| r.at.elapsed() < CEREMONY);
        g.reg.insert(ticket.clone(), Reg { st, at: Instant::now(), rp_id, first });
        Ok(json!({"ticket": ticket, "options": options}))
    }

    /// 建完：核对浏览器交回来的凭据，存下公钥。回这把的编号。第一把的话顺带作废认领码
    pub fn passkey_finish(&self, origin: &str, ticket: &str, credential: &Value, name: &str, first: bool) -> Res<String> {
        let reg = self.inner.lock().unwrap().reg.remove(ticket).filter(|r| r.at.elapsed() < CEREMONY && r.first == first).ok_or_else(Deny::expired)?;
        if first && self.owned() {
            return Err(Deny::claimed());
        }
        let (w, rp_id) = self.webauthn_for(origin).ok_or_else(Deny::no_passkeys)?;
        if rp_id != reg.rp_id {
            return Err(Deny::expired());
        }
        let cred: RegisterPublicKeyCredential = serde_json::from_value(credential.clone()).map_err(|_| Deny::new(400, "BAD_REQUEST", tr!("请求的格式不对")))?;
        let pk = w.finish_passkey_registration(&cred, &reg.st).map_err(|e| {
            tracing::warn!("通行密钥没有建成：{e:?}");
            Deny::new(400, "WEBAUTHN", tr!("通行密钥没有建成，再试一次"))
        })?;
        let id = hex::encode(AsRef::<[u8]>::as_ref(pk.cred_id()));
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
        let data = serde_json::to_string(&pk).map_err(Deny::internal)?;
        self.db(|db| {
            db.execute("INSERT OR REPLACE INTO server_passkeys(id, name, rp_id, data, added_at, last_used) VALUES (?1, ?2, ?3, ?4, ?5, NULL)", params![id, name, rp_id, data, now_ms()])?;
            Ok(())
        })?;
        tracing::info!("加了一把通行密钥（{}，域名 {rp_id}）", if name.is_empty() { "没起名字" } else { name.as_str() });
        if first {
            self.close_claim();
        }
        Ok(id)
    }

    /// 开始用通行密钥登录：回 `{ticket, options}`。通行密钥猜不出来，失败了不锁来源（见 `limit.rs`），只限没用掉的票有几张
    pub fn login_start(&self, origin: &str, ip: IpAddr) -> Res<Value> {
        let (w, rp_id) = self.webauthn_for(origin).ok_or_else(Deny::no_passkeys)?;
        let keys: Vec<Passkey> = self.load_passkeys(Some(&rp_id))?.into_iter().map(|(_, p)| p).collect();
        if keys.is_empty() {
            return Err(Deny::new(409, "NO_PASSKEYS", tr!("这个地址下还没有设过通行密钥")));
        }
        let (options, st) = w.start_passkey_authentication(&keys).map_err(Deny::internal)?;
        let ticket = hex::encode(random_bytes::<16>());
        let mut g = self.inner.lock().unwrap();
        make_room(&mut g.login, ip);
        g.login.insert(ticket.clone(), Ticket { what: (st, rp_id), at: Instant::now(), ip });
        Ok(json!({"ticket": ticket, "options": options}))
    }

    /// 登录：核对通过就建会话，回 Set-Cookie
    pub fn login_finish(&self, origin: &str, ticket: &str, credential: &Value, agent: &str, secure: bool) -> Res<String> {
        let (st, rp_id) = self.inner.lock().unwrap().login.remove(ticket).filter(|v| v.at.elapsed() < CEREMONY).ok_or_else(Deny::expired)?.what;
        let (w, rp_now) = self.webauthn_for(origin).ok_or_else(Deny::no_passkeys)?;
        let cred: PublicKeyCredential = serde_json::from_value(credential.clone()).map_err(|_| Deny::new(400, "BAD_REQUEST", tr!("请求的格式不对")))?;
        let res = match (rp_id == rp_now).then(|| w.finish_passkey_authentication(&cred, &st)) {
            Some(Ok(r)) => r,
            other => {
                if let Some(Err(e)) = other {
                    tracing::warn!("通行密钥登录没有通过：{e:?}");
                }
                return Err(Deny::new(401, "WRONG", tr!("通行密钥没有通过")));
            }
        };
        // 计数器、备份状态变了就存下来；记下上次使用
        let mut used = None;
        for (id, mut pk) in self.load_passkeys(Some(&rp_now))? {
            if pk.cred_id() == res.cred_id() {
                pk.update_credential(&res);
                let data = serde_json::to_string(&pk).map_err(Deny::internal)?;
                self.db(|db| {
                    db.execute("UPDATE server_passkeys SET data = ?2, last_used = ?3 WHERE id = ?1", params![id, data, now_ms()])?;
                    Ok(())
                })?;
                used = Some(id);
            }
        }
        self.new_session("passkey", used, agent, secure).map_err(Deny::from)
    }

    /// `passkey_list`：`[{id, name, addedAt, lastUsed, current}]`
    pub fn passkeys(&self, current: Option<&str>) -> anyhow::Result<Value> {
        self.db(|db| {
            let mut st = db.prepare("SELECT id, name, added_at, last_used FROM server_passkeys ORDER BY added_at")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?)))?;
            Ok(Value::Array(rows.filter_map(Result::ok).map(|(id, name, added, used)| json!({"id": id, "name": name, "addedAt": added, "lastUsed": used, "current": current == Some(id.as_str())})).collect()))
        })
    }

    /// 删一把。最后一把不让删，除非开着访问密码而且设过；用这一把登录的会话一起退出（现在这个除外）
    pub fn passkey_remove(&self, id: &str, current_session: Option<&str>) -> Res<()> {
        let n = self.passkey_count();
        if n <= 1 && !(self.cfg.allow_password && self.has_password()) {
            return Err(Deny::new(400, "LAST", tr!("最后一把通行密钥不能删")));
        }
        let gone = self.db(|db| Ok(db.execute("DELETE FROM server_passkeys WHERE id = ?1", [id])?))?;
        if gone == 0 {
            return Err(Deny::new(404, "NOT_FOUND", tr!("没有这把通行密钥")));
        }
        let mut g = self.inner.lock().unwrap();
        let drop: Vec<String> = g.sessions.iter().filter(|(h, s)| s.passkey_id.as_deref() == Some(id) && Some(h.as_str()) != current_session).map(|(h, _)| h.clone()).collect();
        for h in &drop {
            g.sessions.remove(h);
        }
        std::mem::drop(g);
        let _ = self.db(|db| {
            for h in &drop {
                db.execute("DELETE FROM server_sessions WHERE hash = ?1", [h])?;
            }
            Ok(())
        });
        tracing::info!("删了一把通行密钥，连带退出了 {} 个会话", drop.len());
        Ok(())
    }

    // ------------------------------------------------------------------ 恢复码

    /// 重新生成一组恢复码（原来的全部作废），回明文：只在这一次给出去，库里只有哈希。
    /// 一组共用一个盐：登录时算一次 argon2 就能和整组比
    pub fn recovery_regen(&self) -> anyhow::Result<Vec<String>> {
        let salt = random_bytes::<16>();
        let codes: Vec<String> = (0..RECOVERY_COUNT).map(|_| random_code(10)).collect();
        let hashes: Vec<String> = codes.iter().map(|c| hash_secret(c, &salt)).collect::<anyhow::Result<_>>()?;
        let t = now_ms();
        self.db(|db| {
            let tx = db.unchecked_transaction()?;
            tx.execute("DELETE FROM server_recovery", [])?;
            for h in &hashes {
                tx.execute("INSERT INTO server_recovery(hash, created_at, used_at) VALUES (?1, ?2, NULL)", params![h, t])?;
            }
            tx.commit()?;
            Ok(())
        })?;
        Ok(codes.iter().map(|c| group(c, 5)).collect())
    }

    /// `recovery_status`：`{left, total, at}`
    pub fn recovery_status(&self) -> anyhow::Result<Value> {
        self.db(|db| {
            let (total, left, at): (i64, i64, Option<i64>) = db.query_row("SELECT COUNT(*), COALESCE(SUM(used_at IS NULL), 0), MAX(created_at) FROM server_recovery", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(json!({"left": left, "total": total, "at": at.unwrap_or(0)}))
        })
    }

    /// 用恢复码登录：每个只能用一次
    pub fn recovery_login(&self, code: &str, ip: IpAddr, agent: &str, secure: bool) -> Res<String> {
        let _one = self.verify_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.limiter.check(Gate::Recovery, ip).map_err(Deny::locked)?;
        let code = normalize_code(code);
        let rows: Vec<(i64, String)> = self.db(|db| {
            let mut st = db.prepare("SELECT id, hash FROM server_recovery WHERE used_at IS NULL")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(Result::ok).collect();
            Ok(v)
        })?;
        // 一组一个盐，算一次；没有恢复码时也照样算一次，花的时间一样
        let salt = rows.first().and_then(|(_, h)| salt_of(h)).unwrap_or_else(|| vec![0u8; 16]);
        let mine = hash_secret(&code, &salt).map_err(Deny::from)?;
        let mut hit = None;
        for (id, h) in &rows {
            if same(mine.as_bytes(), h.as_bytes()) {
                hit = Some(*id);
            }
        }
        let Some(id) = hit.filter(|_| code.len() == 10) else {
            let wait = self.limiter.fail(Gate::Recovery, ip);
            return Err(Deny { wait, ..Deny::new(401, "WRONG", tr!("这个恢复码不对，或者已经用过了")) });
        };
        // 标成用过：两个请求同时拿同一个码来，只有一个改得到
        let n = self.db(|db| Ok(db.execute("UPDATE server_recovery SET used_at = ?2 WHERE id = ?1 AND used_at IS NULL", params![id, now_ms()])?))?;
        if n == 0 {
            let wait = self.limiter.fail(Gate::Recovery, ip);
            return Err(Deny { wait, ..Deny::new(401, "WRONG", tr!("这个恢复码不对，或者已经用过了")) });
        }
        self.limiter.pass(Gate::Recovery, ip);
        tracing::info!("用恢复码登录了一次，这个恢复码作废");
        self.new_session("recovery", None, agent, secure).map_err(Deny::from)
    }

    // ------------------------------------------------------------------ 访问密码

    fn check_new_password(&self, password: &str) -> Res<()> {
        if !self.cfg.allow_password {
            return Err(Deny::new(404, "NO_PASSWORD", tr!("这台服务器没有打开访问密码")));
        }
        let n = password.chars().count();
        if n < PASSWORD_MIN {
            return Err(Deny::new(400, "TOO_SHORT", tr!("太短了，至少 {n} 位", n = PASSWORD_MIN)));
        }
        if password.len() > PASSWORD_MAX {
            return Err(Deny::new(400, "TOO_LONG", tr!("太长了")));
        }
        Ok(())
    }

    fn store_password(&self, password: &str) -> anyhow::Result<()> {
        self.kv_set("password", &hash_secret(password, &random_bytes::<16>())?)
    }

    /// 认领时设访问密码（调用方已经核对过「正在设置」的票）。回 Set-Cookie
    pub fn password_setup(&self, password: &str, agent: &str, secure: bool) -> Res<String> {
        if self.owned() {
            return Err(Deny::claimed());
        }
        self.check_new_password(password)?;
        self.store_password(password)?;
        self.close_claim();
        self.new_session("password", None, agent, secure).map_err(Deny::from)
    }

    /// 登录着的主人改访问密码（还没设过的就是设一个）。设过的要先给对原来的
    /// 改完以后别处用密码登录着的会话一起退出（现在这个除外）：密码漏了才会来改，拿旧密码登录着的不该还能再用 30 天。
    /// 和删通行密钥时一样（[`Auth::passkey_remove`]）；用通行密钥、恢复码登录的不受影响
    pub fn password_change(&self, old: Option<&str>, new: &str, ip: IpAddr, current_session: Option<&str>) -> Res<()> {
        self.check_new_password(new)?;
        let _one = self.verify_gate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(stored) = self.kv("password") {
            self.limiter.check(Gate::Password, ip).map_err(Deny::locked)?;
            if !verify_secret(old.unwrap_or(""), &stored) {
                let wait = self.limiter.fail(Gate::Password, ip);
                return Err(Deny { wait, ..Deny::new(401, "WRONG", tr!("原来的密码不对")) });
            }
        }
        self.store_password(new)?;
        let mut g = self.inner.lock().unwrap();
        let drop: Vec<String> = g.sessions.iter().filter(|(h, s)| s.via == "password" && Some(h.as_str()) != current_session).map(|(h, _)| h.clone()).collect();
        for h in &drop {
            g.sessions.remove(h);
        }
        std::mem::drop(g);
        let _ = self.db(|db| {
            for h in &drop {
                db.execute("DELETE FROM server_sessions WHERE hash = ?1", [h])?;
            }
            Ok(())
        });
        tracing::info!("访问密码改了，连带退出了 {} 个用密码登录的会话", drop.len());
        Ok(())
    }

    pub fn password_login(&self, password: &str, ip: IpAddr, agent: &str, secure: bool) -> Res<String> {
        if !self.cfg.allow_password {
            return Err(Deny::new(404, "NO_PASSWORD", tr!("这台服务器没有打开访问密码")));
        }
        let _one = self.verify_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.limiter.check(Gate::Password, ip).map_err(Deny::locked)?;
        // 没设过密码时也照样算一次，花的时间一样
        let stored = self.kv("password");
        let ok = match &stored {
            Some(s) => password.len() <= PASSWORD_MAX && verify_secret(password, s),
            None => {
                let _ = hash_secret(password.get(..password.len().min(PASSWORD_MAX)).unwrap_or(""), &[0u8; 16]);
                false
            }
        };
        if !ok {
            let wait = self.limiter.fail(Gate::Password, ip);
            return Err(Deny { wait, ..Deny::new(401, "WRONG", tr!("密码不对")) });
        }
        self.limiter.pass(Gate::Password, ip);
        self.new_session("password", None, agent, secure).map_err(Deny::from)
    }

    // ------------------------------------------------------------------ 会话

    /// 建一个会话，回 Set-Cookie 的值。库里只存令牌的哈希
    pub fn new_session(&self, via: &str, passkey_id: Option<String>, agent: &str, secure: bool) -> anyhow::Result<String> {
        let t = random_token();
        let h = sha(&t);
        let n = now();
        let agent: String = agent.chars().filter(|c| !c.is_control()).take(200).collect();
        self.db(|db| {
            db.execute("DELETE FROM server_sessions WHERE expires_at <= ?1", [n])?;
            db.execute("INSERT INTO server_sessions(hash, via, passkey_id, agent, created_at, expires_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5)", params![h, via, passkey_id, agent, n, n + SESSION_SECS])?;
            Ok(())
        })?;
        let mut g = self.inner.lock().unwrap();
        g.sessions.retain(|_, s| s.expires_at > n);
        g.sessions.insert(h, Session { via: via.to_string(), passkey_id, expires_at: n + SESSION_SECS, last_seen: n });
        Ok(format!("{COOKIE}={t}; Path=/; Max-Age={SESSION_SECS}; HttpOnly; SameSite=Strict{}", if secure { "; Secure" } else { "" }))
    }

    /// 请求带的会话（有效的话）：回令牌的哈希和会话
    pub fn session(&self, h: &axum::http::HeaderMap) -> Option<(String, Session)> {
        let hash = sha(&cookie(h, COOKIE)?);
        let n = now();
        let mut g = self.inner.lock().unwrap();
        let s = g.sessions.get_mut(&hash).filter(|s| s.expires_at > n)?;
        let touch = n - s.last_seen >= TOUCH_EVERY;
        if touch {
            s.last_seen = n;
        }
        let out = s.clone();
        drop(g);
        if touch {
            let _ = self.db(|db| {
                db.execute("UPDATE server_sessions SET last_seen = ?2 WHERE hash = ?1", params![hash, n])?;
                Ok(())
            });
        }
        Some((hash, out))
    }

    /// 退出登录：这个会话作废。回清掉 Cookie 的 Set-Cookie
    pub fn logout(&self, session_hash: &str, secure: bool) -> String {
        self.inner.lock().unwrap().sessions.remove(session_hash);
        let _ = self.db(|db| {
            db.execute("DELETE FROM server_sessions WHERE hash = ?1", [session_hash])?;
            Ok(())
        });
        clear_cookie(secure)
    }

    // ------------------------------------------------------------------ 设备令牌（浏览器插件）

    /// 许可、拒绝留多久
    fn grant_ttl(&self) -> Duration {
        Duration::from_secs(self.cfg.ext_grant_secs)
    }

    /// 挑战值的样子对不对：验证值的 SHA-256（base64url，43 个字符）
    pub fn challenge_ok(challenge: &str) -> bool {
        challenge.len() == 43 && challenge.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    /// 主人在页面上点了「允许」：记下这个挑战值，等插件拿着验证值来取令牌
    pub fn ext_approve(&self, challenge: &str, browser: &str, os: &str, version: &str) -> Res<()> {
        if !Self::challenge_ok(challenge) {
            return Err(Deny::new(400, "BAD_REQUEST", tr!("请求的格式不对")));
        }
        let clean = |s: &str| -> String { s.chars().filter(|c| !c.is_control()).take(40).collect() };
        let ttl = self.grant_ttl();
        let mut g = self.inner.lock().unwrap();
        g.grants.retain(|_, x| x.at.elapsed() < ttl);
        g.denied.remove(challenge);
        g.grants.insert(challenge.to_string(), Grant { browser: clean(browser), os: clean(os), version: clean(version), at: Instant::now() });
        Ok(())
    }

    /// 主人在页面上点了「不允许」：之前要是点过「允许」也收回；插件来取令牌时回「被拒绝了」
    pub fn ext_deny(&self, challenge: &str) -> Res<()> {
        if !Self::challenge_ok(challenge) {
            return Err(Deny::new(400, "BAD_REQUEST", tr!("请求的格式不对")));
        }
        let ttl = self.grant_ttl();
        let mut g = self.inner.lock().unwrap();
        g.grants.remove(challenge);
        g.denied.retain(|_, at| at.elapsed() < ttl);
        // 登录着的主人才点得到这里，条数本来有限；还是封个顶，免得一直攒
        if g.denied.len() >= 256 {
            g.denied.clear();
        }
        g.denied.insert(challenge.to_string(), Instant::now());
        Ok(())
    }

    /// 插件拿验证值来取令牌：主人允许过（挑战值对得上）就发一个，只发这一次。回 `{token, id, scope}`。
    /// 取不到时说是哪一种：`DENIED` 主人点了「不允许」（只说这一次）；`PENDING` 主人还没点、过期了、已经取过了
    pub fn ext_token(&self, verifier: &str) -> Result<Value, &'static str> {
        use base64::Engine;
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let ttl = self.grant_ttl();
        let grant = {
            let mut g = self.inner.lock().unwrap();
            g.issued.retain(|_, (_, at)| at.elapsed() < std::time::Duration::from_secs(60));
            if let Some((out, _)) = g.issued.get(&challenge) {
                return Ok(out.clone());
            }
            if g.denied.remove(&challenge).is_some_and(|at| at.elapsed() < ttl) {
                return Err("DENIED");
            }
            g.grants.remove(&challenge).filter(|x| x.at.elapsed() < ttl).ok_or("PENDING")?
        };
        let token = format!("cpd_{}", random_token());
        let d = Device { id: hex::encode(random_bytes::<6>()), scope: "extension".into(), browser: grant.browser, os: grant.os, version: grant.version, added_at: now_ms(), last_seen: None };
        let h = sha(&token);
        self.db(|db| {
            db.execute("INSERT INTO server_devices(id, hash, scope, name, browser, os, version, created_at, last_seen) VALUES (?1, ?2, ?3, '', ?4, ?5, ?6, ?7, NULL)", params![d.id, h, d.scope, d.browser, d.os, d.version, d.added_at])?;
            Ok(())
        })
        .map_err(|e| {
            tracing::error!("设备令牌没存下：{e:#}");
            "PENDING"
        })?;
        tracing::info!("给浏览器插件发了一个设备令牌（{} / {}）", d.browser, d.os);
        let out = json!({"token": token, "id": d.id, "scope": d.scope});
        let mut g = self.inner.lock().unwrap();
        g.devices.insert(h, d);
        g.issued.insert(challenge, (out.clone(), Instant::now()));
        Ok(out)
    }

    /// 请求带的设备令牌（`Authorization: Bearer …`）对应的设备
    pub fn device(&self, h: &axum::http::HeaderMap) -> Option<Device> {
        let v = h.get(axum::http::header::AUTHORIZATION)?.to_str().ok()?;
        let token = v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer "))?.trim();
        let hash = sha(token);
        let n = now_ms();
        let mut g = self.inner.lock().unwrap();
        let d = g.devices.get_mut(&hash)?;
        let touch = d.last_seen.is_none_or(|t| n - t >= TOUCH_EVERY * 1000);
        if touch {
            d.last_seen = Some(n);
        }
        let out = d.clone();
        drop(g);
        if touch {
            let _ = self.db(|db| {
                db.execute("UPDATE server_devices SET last_seen = ?2 WHERE hash = ?1", params![hash, n])?;
                Ok(())
            });
        }
        Some(out)
    }

    /// `ext_devices`：`[{id, browser, os, version, addedAt, lastSeen, online}]`。两分钟内来过的算连着
    pub fn devices(&self) -> Value {
        let n = now_ms();
        let mut v: Vec<Device> = self.inner.lock().unwrap().devices.values().cloned().collect();
        v.sort_by_key(|d| d.added_at);
        Value::Array(
            v.into_iter()
                .map(|d| {
                    let online = d.last_seen.is_some_and(|t| n - t < 120_000);
                    let mut j = serde_json::to_value(&d).unwrap_or_default();
                    j["online"] = online.into();
                    j
                })
                .collect(),
        )
    }

    /// 吊销一台设备：它的令牌马上不能用
    pub fn device_revoke(&self, id: &str) -> bool {
        let mut g = self.inner.lock().unwrap();
        let n = g.devices.len();
        g.devices.retain(|_, d| d.id != id);
        let gone = g.devices.len() != n;
        // 刚发出去、还留着准备重发的那一份也不留了
        g.issued.retain(|_, (out, _)| out["id"] != id);
        drop(g);
        // 范围 phone 的是手机，归 `phone.rs` 管（`phone_revoke`）：这里不碰，不然库里那一行没了、它内存里那份还认着这台手机
        let _ = self.db(|db| {
            db.execute("DELETE FROM server_devices WHERE id = ?1 AND scope <> 'phone'", [id])?;
            Ok(())
        });
        gone
    }
}

pub fn clear_cookie(secure: bool) -> String {
    format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict{}", if secure { "; Secure" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 登录票按来源限：别人要再多张，丢的都是他自己的，主人那张一直在（安全扫描 F2）
    #[test]
    fn tickets_are_capped_per_source() {
        let mut all: HashMap<String, Ticket<()>> = HashMap::new();
        let mut n = 0u32;
        let mut take = |all: &mut HashMap<String, Ticket<()>>, ip: IpAddr| {
            make_room(all, ip);
            n += 1;
            all.insert(format!("t{n}"), Ticket { what: (), at: Instant::now(), ip });
            format!("t{n}")
        };
        let owner = take(&mut all, "192.0.2.1".parse().unwrap());
        for _ in 0..3000 {
            take(&mut all, "198.51.100.7".parse().unwrap());
        }
        assert_eq!(all.len(), TICKETS_PER_SOURCE + 1);
        // IPv6：同一个 /64 换着地址要，算一个来源
        for i in 0..1000u32 {
            take(&mut all, format!("2001:db8:1:1::{i:x}").parse().unwrap());
        }
        assert_eq!(all.len(), TICKETS_PER_SOURCE * 2 + 1);
        // 手里有一整个 /48：每个 /64 各要一张，总数到顶以后丢的也是这个 /48 里的
        for i in 0..(TICKETS as u32 + 500) {
            take(&mut all, format!("2001:db8:2:{i:x}::1").parse().unwrap());
        }
        assert_eq!(all.len(), TICKETS);
        assert!(all.contains_key(&owner));
        // 过期的不占地方
        if let Some(old) = Instant::now().checked_sub(CEREMONY) {
            all.values_mut().for_each(|t| t.at = old);
            make_room(&mut all, "192.0.2.1".parse().unwrap());
            assert!(all.is_empty());
        }
    }
}
