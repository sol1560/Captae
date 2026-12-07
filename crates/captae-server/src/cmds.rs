//! 服务器才有的命令，和 `captae-api` 的命令并排在 `POST /api/<命令名>` 下面：先查这里，没有再交给 `captae-api`（入口 Web）。
//! 这些命令桌面端没有，所以不进 `captae-api` 的权限表（那张表核对的是桌面端的全部命令）。能调它们的只有登录过的主人（会话）。
//!
//! | 命令 | 做什么 |
//! |---|---|
//! | `server_status`、`server_about`、`server_check_update` | 版本、部署方式、存储、登录方式；镜像和有没有新版 |
//! | `proxy_test` | 测试代理：出口在哪、读不读得到一条 YouTube 公开视频 |
//! | `passkey_list`、`passkey_add_start`、`passkey_add_finish`、`passkey_remove` | 通行密钥：列出、再加一把（两步，中间是浏览器的系统窗口）、删掉 |
//! | `recovery_status`、`recovery_regen` | 恢复码还剩几个、重新生成 |
//! | `password_change` | 改访问密码（开了 `CAPTAE_ALLOW_PASSWORD` 才有） |
//! | `session_logout` | 退出登录 |
//! | `cookies_list`、`cookies_upload`、`cookies_remove` | 已登录的网站：列出、上传 cookies.txt、删掉 |
//! | `ext_devices`、`ext_revoke`、`ext_approve`、`extension_status` | 连上来的浏览器插件：列出、撤销、允许一个来连接的；有没有插件连着 |
//! | `ext_pair`、`ext_deny` | 批准页：这一次连接的配对码（和插件面板上的核对）；主人点了「不允许」 |
//! | `library_delete`、`library_trash` | 删文件（服务器上没有废纸篓；后一个是界面上「删除」调的名字，桌面端同名的命令是移到废纸篓） |
//! | `phone_status`、`phone_enable`、`phone_pairing`、`phone_revoke` | 手机：开关和配对过的手机、打开 / 关掉、出配对二维码、断开一台（`phone.rs`） |
//!
//! 另外有几条 `captae-api` 的命令在这里多做一点（[`run`] 的后半段）：`boot`（页面告诉服务器浏览器的语言）、
//! `set_settings`（语言跟着浏览器）、`library_get` / `library_query`（带上「这台浏览器放不放得了」）。

use crate::auth::Deny;
use crate::{play, status, Ctx, Srv};
use captae_api::Fail;
use captae_core::login_server::{self, Via};
use captae_core::tr;
use serde_json::{json, Value};

/// 服务器自己的命令（给文档和测试用：每条都要登录、都不在 `captae-api` 的表里）
pub const SERVER_COMMANDS: &[&str] = &[
    "server_status",
    "server_about",
    "server_check_update",
    "proxy_test",
    "passkey_list",
    "passkey_add_start",
    "passkey_add_finish",
    "passkey_remove",
    "recovery_status",
    "recovery_regen",
    "password_change",
    "session_logout",
    "cookies_list",
    "cookies_upload",
    "cookies_remove",
    "ext_devices",
    "ext_revoke",
    "ext_approve",
    "ext_pair",
    "ext_deny",
    "extension_status",
    "library_delete",
    "library_trash",
    "phone_status",
    "phone_enable",
    "phone_pairing",
    "phone_revoke",
];

/// 一条命令的结果：返回值，可能还要改 Cookie（退出登录）
pub struct Reply {
    pub value: Value,
    pub cookie: Option<String>,
}

impl From<Value> for Reply {
    fn from(value: Value) -> Reply {
        Reply { value, cookie: None }
    }
}

fn fail(d: Deny) -> Fail {
    if d.status == 400 {
        Fail::BadRequest(d.message)
    } else {
        Fail::Failed(d.message)
    }
}

fn s_arg(a: &Value, k: &str) -> String {
    a.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn need(a: &Value, k: &str) -> Result<String, Fail> {
    a.get(k).and_then(Value::as_str).map(str::to_string).ok_or_else(|| Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = k)))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, Fail> + Send + 'static) -> Result<T, Fail> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Fail::Failed(e.to_string()))?
}

pub async fn run(s: &Srv, cmd: &str, args: Value, ctx: &Ctx) -> Result<Reply, Fail> {
    let a = &s.auth;
    let current_key = ctx.session.as_ref().and_then(|(_, x)| x.passkey_id.clone());
    let v: Value = match cmd {
        // ---------------- 服务器状态
        "server_status" => status::server_status(s, ctx).await?,
        "server_about" => status::server_about(s),
        "server_check_update" => status::check_update(s).await,
        "proxy_test" => status::proxy_test(s, &s_arg(&args, "url")).await?,

        // ---------------- 通行密钥、恢复码、访问密码、会话
        "passkey_list" => a.passkeys(current_key.as_deref())?,
        "passkey_add_start" => a.passkey_start(&ctx.origin, false).map_err(fail)?,
        "passkey_add_finish" => {
            let (s2, origin) = (s.clone(), ctx.origin.clone());
            blocking(move || {
                s2.auth.passkey_finish(&origin, &s_arg(&args, "ticket"), args.get("credential").unwrap_or(&Value::Null), &s_arg(&args, "name"), false).map_err(fail)?;
                Ok(s2.auth.passkeys(current_key.as_deref())?)
            })
            .await?
        }
        "passkey_remove" => {
            a.passkey_remove(&need(&args, "id")?, ctx.session.as_ref().map(|x| x.0.as_str())).map_err(fail)?;
            a.passkeys(current_key.as_deref())?
        }
        "recovery_status" => a.recovery_status()?,
        "recovery_regen" => {
            let s2 = s.clone();
            blocking(move || {
                let codes = s2.auth.recovery_regen()?;
                Ok(json!({"status": s2.auth.recovery_status()?, "codes": codes}))
            })
            .await?
        }
        "password_change" => {
            let (s2, ip, cur) = (s.clone(), ctx.ip, ctx.session.as_ref().map(|x| x.0.clone()));
            blocking(move || s2.auth.password_change(args.get("old").and_then(Value::as_str), &s_arg(&args, "password"), ip, cur.as_deref()).map_err(fail)).await?;
            Value::Null
        }
        "session_logout" => {
            let c = match &ctx.session {
                Some((hash, _)) => a.logout(hash, ctx.secure),
                None => crate::auth::clear_cookie(ctx.secure),
            };
            return Ok(Reply { value: Value::Null, cookie: Some(c) });
        }

        // ---------------- 已登录的网站
        "cookies_list" => serde_json::to_value(s.jar.summary()?)?,
        "cookies_upload" => {
            // 页面把文件的内容原样发来（几十 KB 到一两 MB）。读不了的说是哪一行；cookie 的值不进日志、不进回应
            let text = need(&args, "text")?;
            let s2 = s.clone();
            blocking(move || {
                let cookies = login_server::parse_netscape(&text).map_err(|e| Fail::Failed(e.to_string()))?;
                Ok(serde_json::to_value(s2.jar.put(cookies, Via::File, "", None)?)?)
            })
            .await?
        }
        "cookies_remove" => serde_json::to_value(s.jar.remove(&need(&args, "site")?)?)?,

        // ---------------- 浏览器插件
        "ext_devices" => a.devices(),
        "ext_revoke" => {
            a.device_revoke(&need(&args, "id")?);
            a.devices()
        }
        "ext_approve" => {
            a.ext_approve(&need(&args, "challenge")?, &s_arg(&args, "browser"), &s_arg(&args, "os"), &s_arg(&args, "version")).map_err(fail)?;
            Value::Null
        }
        // 批准页上显示的配对码：主人拿它和插件面板上的那个核对（算法和为什么由服务器算见 ext.rs）
        "ext_pair" => {
            let c = need(&args, "challenge")?;
            if !crate::auth::Auth::challenge_ok(&c) {
                return Err(Fail::BadRequest(tr!("请求的格式不对")));
            }
            json!({"code": crate::ext::pair_code(&c)})
        }
        "ext_deny" => {
            a.ext_deny(&need(&args, "challenge")?).map_err(fail)?;
            Value::Null
        }

        // 上手清单里「把浏览器插件连上来」那一项、侧栏的小圆点问的：有没有浏览器的插件连着这台服务器。
        // 桌面端同名的命令问的是本机的连接程序；这里按设备令牌来（两分钟内来过的算连着），回的形状一样
        "extension_status" => {
            let list = a.devices();
            let list = list.as_array().cloned().unwrap_or_default();
            let last = list.iter().max_by_key(|d| d["lastSeen"].as_i64().unwrap_or(0));
            json!({
                "connected": list.iter().any(|d| d["online"] == true),
                "lastSeen": last.and_then(|d| d["lastSeen"].as_i64()),
                "version": last.and_then(|d| d["version"].as_str()).filter(|v| !v.is_empty()),
                "browser": last.and_then(|d| d["browser"].as_str()).map(str::to_ascii_lowercase).unwrap_or_else(|| "chrome".into()),
            })
        }

        // ---------------- 素材库
        // 界面上「删除」调的是桌面端那条命令的名字 `library_trash`（确认以后、能撤销的那几秒过了才调）：在服务器上就是直接删
        "library_delete" | "library_trash" => {
            let id = args.get("id").and_then(Value::as_i64).ok_or_else(|| Fail::BadRequest(tr!("这条命令的参数 {name} 不对", name = "id")))?;
            library_delete(s, id).await?;
            Value::Null
        }

        // ---------------- 手机（phone.rs）
        "phone_status" | "phone_enable" | "phone_pairing" | "phone_revoke" => crate::phone::command(s, cmd, &args, ctx)?,

        // ---------------- captae-api 的命令，有几条多做一点
        "boot" => {
            // 「跟随系统」在网页版是跟随浏览器：页面把浏览器的语言告诉服务器（容器里的系统语言是英文，没有意义）。
            // 设置里没指定语言时，服务器生成的文字（任务记录、报错）也用它，并且记下来，重启以后照旧
            let lang = args.get("lang").and_then(Value::as_str).and_then(captae_core::i18n::Lang::parse);
            if let Some(l) = lang {
                if s.core.settings().language.is_empty() && captae_core::i18n::current() != l {
                    captae_core::i18n::set(l);
                }
                if a.note("browser_lang").as_deref() != Some(l.code()) {
                    a.set_note("browser_lang", l.code());
                }
            }
            let mut v = s.api.call("boot", json!({}), None).await?;
            if let Some(l) = lang.or_else(|| a.note("browser_lang").and_then(|x| captae_core::i18n::Lang::parse(&x))) {
                v["systemLang"] = l.code().into();
                if s.core.settings().language.is_empty() {
                    v["lang"] = l.code().into();
                }
            }
            v
        }
        "set_settings" => {
            let v = s.api.call(cmd, args, None).await?;
            // 改回「跟随浏览器」：核心库会按容器的系统语言来，这里换回页面告诉过的那个
            if s.core.settings().language.is_empty() {
                if let Some(l) = a.note("browser_lang").and_then(|x| captae_core::i18n::Lang::parse(&x)) {
                    captae_core::i18n::set(l);
                }
            }
            v
        }
        "library_get" => {
            let mut v = s.api.call(cmd, args, None).await?;
            play::attach(&s.core, &mut v, true).await;
            v
        }
        "library_query" => {
            let mut v = s.api.call(cmd, args, None).await?;
            if let Some(items) = v.get_mut("items").and_then(Value::as_array_mut) {
                for it in items {
                    play::attach(&s.core, it, false).await;
                }
            }
            v
        }
        _ => s.api.call(cmd, args, None).await?,
    };
    Ok(v.into())
}

/// 删文件：服务器上没有废纸篓，直接删掉文件（复刻的整站是整个文件夹）和素材库里这一条。
/// 只删保存位置下面的；文件已经不在了就只去掉记录。对象存储里的那一份（文件和封面）一起删
async fn library_delete(s: &Srv, id: i64) -> Result<(), Fail> {
    let core = &s.core;
    let a = core.lib.get(id)?.ok_or_else(|| Fail::Failed(tr!("素材不存在")))?;
    // 对象存储里的先删：那边没删掉就不动记录（不然桶里留下一个没人记着的文件）
    if let Err(e) = core.file_delete(&a.path).await {
        return Err(Fail::Failed(tr!("文件没删掉：{err}", err = e)));
    }
    if let Some(t) = &a.thumb {
        if let Err(e) = core.file_delete(t).await {
            tracing::warn!("对象存储里的封面没删掉：{e:#}");
        }
    }
    if let Ok(real) = a.path.canonicalize() {
        let p = &core.paths;
        let roots = [&p.movies, &p.music, &p.pictures, &p.documents];
        let inside = roots.iter().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(&r) && real != r);
        if !inside {
            return Err(Fail::Failed(tr!("这个文件不在 Captae 的保存位置里，没有删")));
        }
        let r = if real.is_dir() { tokio::fs::remove_dir_all(&real).await } else { tokio::fs::remove_file(&real).await };
        if let Err(e) = r {
            return Err(Fail::Failed(tr!("文件没删掉：{err}", err = e)));
        }
    }
    captae_core::ops::library::remove(core, id)?;
    Ok(())
}
