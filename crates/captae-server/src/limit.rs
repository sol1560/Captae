//! 登录、认领、恢复码、访问密码这几个入口的限速：按来源地址一道、全局一道，只数失败的。
//!
//! 数值和理由：
//! - **按来源地址**：15 分钟里失败 5 次就锁，第一次锁 60 秒，之后每次翻倍，最长 1 小时；成功一次清零。
//!   正常人输错两三次就会停下来看一眼，5 次以内不受影响；锁的时间翻倍是为了让一直试的脚本越来越慢。
//!   IPv6 按前 64 位算一个来源（一个用户手里常常是一整段）。
//! - **全局**（不分来源，每个入口各算各的）：15 分钟里失败 30 次就整个入口锁 60 秒，这 15 分钟里之后每再失败一次再锁 60 秒
//!   （次数不清零，等这个时间窗过去才从头算）。挡的是换着 IP 试的：
//!   恢复码是 50 位随机，全局每 15 分钟最多 40 多次，一天四千次左右，猜中一个要几亿年；访问密码至少 12 位。
//!   代价是有人能故意把恢复码、访问密码这两个入口顶住（每分钟失败 30 次），所以通行密钥登录不进全局这一道
//!   （它猜不了，按来源那一道只是不让人一直敲）：有通行密钥的主人不会被别人锁在外面。
//! - 锁着的时候直接回「等多少秒」，不去验（不给计时的机会，也不白算 argon2）。
//!
//! 记在素材库的 `server_limits` 表里（重启不清零），内存里留一份。来源地址怎么认见 `lib.rs` 的 `client_ip`。

use captae_core::library::rusqlite::params;
use captae_core::Core;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

pub const WINDOW: i64 = 15 * 60;
pub const IP_FAILS: u32 = 5;
pub const GLOBAL_FAILS: u32 = 30;
pub const LOCK_BASE: i64 = 60;
pub const LOCK_MAX: i64 = 3600;
/// 内存里最多记多少个来源；超了先丢掉过了时间窗、没锁着的
const MAX_BUCKETS: usize = 20_000;

/// 哪个入口
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Claim,
    Passkey,
    Recovery,
    Password,
    /// 手机拿配对值来换令牌（`phone.rs`）
    Pair,
}

impl Gate {
    fn name(self) -> &'static str {
        match self {
            Gate::Claim => "claim",
            Gate::Passkey => "passkey",
            Gate::Recovery => "recovery",
            Gate::Password => "password",
            Gate::Pair => "pair",
        }
    }
    /// 进不进全局那一道
    fn global(self) -> bool {
        self != Gate::Passkey
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Bucket {
    fails: u32,
    first_at: i64,
    locked_until: i64,
    locks: u32,
}

pub struct Limiter {
    core: Core,
    mem: Mutex<HashMap<String, Bucket>>,
    /// 测试里把钟往后拨（秒）
    skew: AtomicI64,
}

/// 来源地址在桶里的写法：IPv4 原样，IPv6 取前 64 位
pub fn ip_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v) => v.to_string(),
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => m.to_string(),
            None => {
                let s = v.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

impl Limiter {
    pub fn load(core: &Core) -> Limiter {
        let now = captae_core::util::now_ms() / 1000;
        let mem = core
            .lib
            .server_db(|db| {
                // 早就过了时间窗、也没锁着的不用留
                db.execute("DELETE FROM server_limits WHERE locked_until < ?1 AND first_at < ?2", params![now, now - 86_400])?;
                let mut st = db.prepare("SELECT bucket, fails, first_at, locked_until, locks FROM server_limits")?;
                let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, Bucket { fails: r.get(1)?, first_at: r.get(2)?, locked_until: r.get(3)?, locks: r.get(4)? })))?;
                Ok(rows.filter_map(Result::ok).collect::<HashMap<_, _>>())
            })
            .unwrap_or_default();
        Limiter { core: core.clone(), mem: Mutex::new(mem), skew: AtomicI64::new(0) }
    }

    fn now(&self) -> i64 {
        captae_core::util::now_ms() / 1000 + self.skew.load(Ordering::Relaxed)
    }

    /// 把钟往后拨（测试用：不用真的等一分钟）
    pub fn advance(&self, secs: i64) {
        self.skew.fetch_add(secs, Ordering::Relaxed);
    }

    fn save(&self, key: &str, b: &Bucket) {
        let r = self.core.lib.server_db(|db| {
            db.execute("INSERT OR REPLACE INTO server_limits(bucket, fails, first_at, locked_until, locks) VALUES (?1, ?2, ?3, ?4, ?5)", params![key, b.fails, b.first_at, b.locked_until, b.locks])?;
            Ok(())
        });
        if let Err(e) = r {
            tracing::warn!("限速的记录没写进库：{e:#}");
        }
    }

    /// 现在能不能试。不能就回还要等多少秒（至少 1）
    pub fn check(&self, gate: Gate, ip: IpAddr) -> Result<(), u64> {
        let now = self.now();
        let g = self.mem.lock().unwrap();
        let mut wait = 0;
        for key in [Some(format!("{}|{}", gate.name(), ip_key(ip))), gate.global().then(|| format!("{}|*", gate.name()))].into_iter().flatten() {
            if let Some(b) = g.get(&key) {
                wait = wait.max(b.locked_until - now);
            }
        }
        if wait > 0 {
            Err(wait as u64)
        } else {
            Ok(())
        }
    }

    /// 记一次失败。这次失败把这个来源（或者整个入口）锁上了就回要等多少秒
    pub fn fail(&self, gate: Gate, ip: IpAddr) -> Option<u64> {
        let now = self.now();
        let mut g = self.mem.lock().unwrap();
        if g.len() > MAX_BUCKETS {
            g.retain(|_, b| b.locked_until > now || now - b.first_at <= WINDOW);
        }
        let mut wait = 0i64;
        let mut hit = |key: String, limit: u32, grow: bool, g: &mut HashMap<String, Bucket>| {
            let b = g.entry(key.clone()).or_default();
            if now - b.first_at > WINDOW {
                b.fails = 0;
                b.first_at = now;
            }
            // 上次锁完一天里没再犯：从头算
            if b.locks > 0 && now - b.locked_until > 86_400 {
                b.locks = 0;
            }
            b.fails += 1;
            if b.fails >= limit {
                let secs = if grow { (LOCK_BASE << b.locks.min(10)).min(LOCK_MAX) } else { LOCK_BASE };
                b.locked_until = now + secs;
                b.locks += 1;
                // 按来源的：从头数（下一次锁得更久）。全局的不清零：不然锁完 60 秒又能连着试 30 次，
                // 实际是「每分钟 30 次」（一天四万次），不是上面写的「每 15 分钟 30 多次」
                if grow {
                    b.fails = 0;
                    b.first_at = now;
                }
                wait = wait.max(secs);
            }
            let snap = *b;
            self.save(&key, &snap);
        };
        hit(format!("{}|{}", gate.name(), ip_key(ip)), IP_FAILS, true, &mut g);
        if gate.global() {
            hit(format!("{}|*", gate.name()), GLOBAL_FAILS, false, &mut g);
        }
        (wait > 0).then_some(wait as u64)
    }

    /// 成功了：这个来源在这个入口的记录清掉（全局那一道不清，它数的是所有人的失败）
    pub fn pass(&self, gate: Gate, ip: IpAddr) {
        let key = format!("{}|{}", gate.name(), ip_key(ip));
        if self.mem.lock().unwrap().remove(&key).is_some() {
            let _ = self.core.lib.server_db(|db| {
                db.execute("DELETE FROM server_limits WHERE bucket = ?1", [&key])?;
                Ok(())
            });
        }
    }
}
