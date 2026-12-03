//! 「状态存在哪」：设置、AI 模型的密钥、队列、登录过的网站、预设。
//!
//! - 桌面端、命令行、手机端：照旧是数据目录里的五个文件（`settings.json`、`secrets.json`、`queue.json`、`logins.json`、`presets.json`），一行为不变。
//! - 服务器模式（`Core::open_server`）：存进素材库那个 SQLite 的 `server_state` 表，一个键一行。
//!   按用量计费的平台上磁盘是临时的，只把这一个库持续复制出去（Litestream），全部状态就跟着走；
//!   文件和库分开同步的话，丢失的时间窗不一样，文件一多唤醒也跟着变慢（验证 S6 4.2）。
//!
//! 已经有这五个文件的数据卷第一次用新版打开时搬进库：库里还没有这个键的读进去，然后把文件改名成 `<名字>.migrated` 留着，每个文件记一行日志。
//! 库里已经有这个键时以库为准（上次搬到一半），文件照样改名。

use crate::config::{Paths, Settings};
use crate::library::Library;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// 建表。和 `library.rs` 的 `SERVER_SCHEMA` 一样只在服务器模式下建
const SCHEMA: &str = r#"
-- 原来散在数据目录里的几个 json 文件：settings / secrets / queue / logins / presets，一个键一行，值是原来那个文件的内容
CREATE TABLE IF NOT EXISTS server_state (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL,
  at    INTEGER NOT NULL
);
"#;

/// 五个键和它们原来的文件名
const FILES: &[(&str, &str)] = &[("settings", "settings.json"), ("secrets", "secrets.json"), ("queue", "queue.json"), ("logins", "logins.json"), ("presets", "presets.json")];

/// 搬完以后原文件的名字：`settings.json` → `settings.json.migrated`
pub const MIGRATED_SUFFIX: &str = ".migrated";

/// 状态存在文件里还是库里
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Files,
    Db,
}

fn get(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.prepare_cached("SELECT value FROM server_state WHERE key = ?1")?.query_row([key], |r| r.get(0)).optional()?)
}

fn put(db: &Connection, key: &str, value: &str) -> Result<()> {
    db.prepare_cached("INSERT INTO server_state (key, value, at) VALUES (?1, ?2, ?3) ON CONFLICT(key) DO UPDATE SET value = excluded.value, at = excluded.at")?.execute(params![key, value, crate::util::now_ms()])?;
    Ok(())
}

impl State {
    /// 服务器模式：建表，把数据目录里还在的旧文件搬进库。返回搬了哪几个（文件名）
    pub fn open_db(lib: &Library, paths: &Paths) -> Result<(State, Vec<String>)> {
        lib.with_db(|db| {
            db.execute_batch(SCHEMA)?;
            Ok(())
        })?;
        let moved = migrate(lib, paths)?;
        Ok((State::Db, moved))
    }

    fn read(self, lib: &Library, key: &str) -> Option<String> {
        debug_assert_eq!(self, State::Db);
        match lib.with_db(|db| get(db, key)) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("从库里读 {key} 失败：{e:#}");
                None
            }
        }
    }

    fn write(self, lib: &Library, key: &str, value: &str) -> Result<()> {
        debug_assert_eq!(self, State::Db);
        lib.with_db(|db| put(db, key, value))
    }

    pub fn settings(self, lib: &Library, paths: &Paths) -> Settings {
        match self {
            State::Files => Settings::load(&paths.settings()),
            State::Db => Settings::from_parts(self.read(lib, "settings").as_deref(), self.read(lib, "secrets").as_deref()),
        }
    }

    pub fn save_settings(self, lib: &Library, paths: &Paths, s: &Settings) -> Result<()> {
        match self {
            State::Files => s.save(&paths.settings()),
            State::Db => {
                let (settings, secrets) = s.to_parts()?;
                // 两条一起写：不会出现设置是新的、密钥还是旧的
                lib.with_db(|db| {
                    let tx = db.unchecked_transaction()?;
                    put(&tx, "settings", &settings)?;
                    put(&tx, "secrets", &secrets)?;
                    tx.commit()?;
                    Ok(())
                })
            }
        }
    }

    pub fn presets(self, lib: &Library, paths: &Paths) -> Vec<crate::presets::Preset> {
        match self {
            State::Files => crate::presets::load(&paths.presets()),
            State::Db => self.read(lib, "presets").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(crate::presets::defaults),
        }
    }

    pub fn save_presets(self, lib: &Library, paths: &Paths, v: &[crate::presets::Preset]) -> Result<()> {
        match self {
            State::Files => crate::presets::save(&paths.presets(), v),
            State::Db => self.write(lib, "presets", &serde_json::to_string(v)?),
        }
    }

    pub fn logins(self, lib: &Library, paths: &Paths) -> crate::login::Logins {
        match self {
            State::Files => crate::login::Logins::load(&paths.logins()),
            State::Db => self.read(lib, "logins").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default(),
        }
    }

    pub fn save_logins(self, lib: &Library, paths: &Paths, l: &crate::login::Logins) -> Result<()> {
        match self {
            State::Files => l.save(&paths.logins()),
            State::Db => self.write(lib, "logins", &serde_json::to_string(l)?),
        }
    }

    /// 队列（`queue.json` 的内容）。没有存过是 None
    pub fn queue(self, lib: &Library, paths: &Paths) -> Option<Vec<u8>> {
        match self {
            State::Files => std::fs::read(paths.data.join("queue.json")).ok(),
            State::Db => self.read(lib, "queue").map(String::into_bytes),
        }
    }

    pub fn save_queue(self, lib: &Library, paths: &Paths, bytes: &[u8]) -> Result<()> {
        match self {
            State::Files => Ok(std::fs::write(paths.data.join("queue.json"), bytes)?),
            // 内容没变就不写：任务的进度不存盘，状态没变时一次写入都不该有（库在持续复制，写一次就传一次）
            State::Db => {
                let text = String::from_utf8_lossy(bytes);
                if self.read(lib, "queue").as_deref() == Some(text.as_ref()) {
                    return Ok(());
                }
                self.write(lib, "queue", &text)
            }
        }
    }
}

/// 把数据目录里还在的旧文件搬进库，原文件改名留着。返回搬了（改名了）哪几个文件
fn migrate(lib: &Library, paths: &Paths) -> Result<Vec<String>> {
    let mut moved = vec![];
    for (key, name) in FILES {
        let file = paths.data.join(name);
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let readable = serde_json::from_str::<serde_json::Value>(&text).is_ok();
        let had = lib.with_db(|db| Ok(get(db, key)?.is_some()))?;
        let what = if had {
            "库里已经有了，以库为准"
        } else if !readable {
            "内容读不了，没有搬"
        } else {
            lib.with_db(|db| put(db, key, &text))?;
            "已经搬进库"
        };
        let kept = paths.data.join(format!("{name}{MIGRATED_SUFFIX}"));
        match std::fs::rename(&file, &kept) {
            Ok(()) => tracing::info!("状态收进素材库：{name} {what}，原文件改名成 {}", kept.display()),
            // 改不了名（只读的卷？）：库里已经有了，下次打开还会走到这里，不影响使用
            Err(e) => tracing::warn!("状态收进素材库：{name} {what}，但原文件没能改名（{e}）"),
        }
        moved.push((*name).to_string());
    }
    // 旧版把密钥写在 settings.json 里、没有 secrets.json：读的时候认（Settings::from_parts），这里顺手分成两条
    if moved.iter().any(|n| n == "settings.json") {
        let s = State::Db;
        if s.read(lib, "secrets").is_none() {
            let cur = s.settings(lib, paths);
            if !cur.llm_api_key.is_empty() {
                s.save_settings(lib, paths, &cur)?;
            }
        }
    }
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Core, Options};
    use std::sync::Arc;

    async fn server(dir: &std::path::Path) -> Core {
        Core::open_server(Options { paths: Paths::portable(dir), sidecar_dir: None, restore: true }, Arc::new(crate::tools::DesktopRunner)).await.unwrap()
    }

    fn state_files(dir: &std::path::Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir.join("data")).unwrap().filter_map(|e| e.ok()).filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with("library.sqlite")).collect();
        v.sort();
        v
    }

    /// 服务器模式：设置、密钥、预设、登录记录、队列都在库里，数据目录里不出现那五个文件；重新打开都还在
    #[tokio::test]
    async fn server_state_lives_in_the_library() {
        let dir = tempfile::tempdir().unwrap();
        {
            let core = server(dir.path()).await;
            assert_eq!(core.state, State::Db);
            core.patch_settings(&serde_json::json!({"concurrency": 5, "autoUpdate": false, "proxyMode": "none", "llmBaseUrl": "https://api.example.com/v1", "llmApiKey": "sk-test-1234abcd"})).unwrap();
            let mut ps = core.presets();
            ps.truncate(1);
            ps[0].name = "只留这一个".into();
            core.set_presets(ps).unwrap();
            core.login_mark("bilibili", crate::login::How::Login, Some(1_700_000_000_000));
            // 一条下不成的任务（地址是保留的 .invalid）：进了队列就会存一次
            core.add(crate::AddRequest { url: "https://example.invalid/a.mp4".into(), ..Default::default() }).unwrap();
            for _ in 0..50 {
                if core.lib.with_db(|db| get(db, "queue")).unwrap().is_some_and(|q| q.contains("example.invalid")) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            }
        }
        assert_eq!(state_files(dir.path()), Vec::<String>::new(), "服务器模式不该在数据目录里写状态文件");
        let core = server(dir.path()).await;
        let s = core.settings();
        assert_eq!((s.concurrency, s.llm_api_key.as_str(), s.llm_key_hint.as_str()), (5, "sk-test-1234abcd", "…abcd"));
        assert_eq!(core.presets().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["只留这一个"]);
        assert!(core.logins().get("bilibili").is_some());
        assert!(core.jobs().iter().any(|j| j.url == "https://example.invalid/a.mp4"), "队列是从库里恢复出来的");
        // 密钥不和设置放在同一条里
        let (settings, secrets) = core.lib.with_db(|db| Ok((get(db, "settings")?.unwrap(), get(db, "secrets")?.unwrap()))).unwrap();
        assert!(!settings.contains("sk-test") && !settings.contains("llmKeyHint") && secrets.contains("sk-test-1234abcd"));
    }

    /// 已经有五个文件的数据卷：第一次用新版打开时搬进库，原文件改名留着；再打开一次不重复搬，也不拿改了名的文件盖掉库里的
    #[tokio::test]
    async fn old_files_move_into_the_library_once() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.json"), r#"{"concurrency": 7, "autoUpdate": false, "proxyMode": "manual", "proxyUrl": "socks5://u:p@10.0.0.2:1080", "language": "zh-CN"}"#).unwrap();
        std::fs::write(data.join("secrets.json"), r#"{"llmApiKey": "sk-old-9999"}"#).unwrap();
        std::fs::write(data.join("logins.json"), r#"{"sites": [{"site": "youtube", "how": "login", "at": 1700000000000}], "told": ["youtube"]}"#).unwrap();
        std::fs::write(data.join("presets.json"), serde_json::to_vec(&crate::presets::defaults().into_iter().take(2).collect::<Vec<_>>()).unwrap()).unwrap();
        let req = crate::AddRequest { url: "https://example.invalid/old.mp4".into(), ..Default::default() };
        std::fs::write(data.join("queue.json"), serde_json::to_vec(&serde_json::json!([{"req": req, "title": "旧任务", "pri": 0, "err": null, "job": {"state": "pause", "phase": "dl"}}])).unwrap()).unwrap();
        {
            let core = server(dir.path()).await;
            let s = core.settings();
            assert_eq!((s.concurrency, s.proxy_url.as_str(), s.llm_api_key.as_str()), (7, "socks5://u:p@10.0.0.2:1080", "sk-old-9999"));
            assert_eq!(core.presets().len(), 2);
            assert!(core.logins().get("youtube").is_some());
            let j = core.jobs().into_iter().find(|j| j.url == "https://example.invalid/old.mp4").expect("旧队列里的任务恢复出来了");
            assert_eq!((j.title.as_str(), j.state), ("旧任务", crate::JobState::Pause));
            core.patch_settings(&serde_json::json!({"concurrency": 2})).unwrap();
        }
        assert_eq!(state_files(dir.path()), ["logins.json.migrated", "presets.json.migrated", "queue.json.migrated", "secrets.json.migrated", "settings.json.migrated"]);
        assert!(std::fs::read_to_string(data.join("settings.json.migrated")).unwrap().contains("\"concurrency\": 7"), "原文件的内容原样留着");
        // 再打开：以库为准（刚才改成了 2），没有新的文件
        let core = server(dir.path()).await;
        assert_eq!(core.settings().concurrency, 2);
        assert_eq!(state_files(dir.path()).len(), 5);
        // 有人把旧文件又放了回来（从备份里拷的）：库里已经有了，不拿它盖，照样改名
        drop(core);
        std::fs::write(data.join("settings.json"), r#"{"concurrency": 9}"#).unwrap();
        let core = server(dir.path()).await;
        assert_eq!(core.settings().concurrency, 2);
        assert!(!data.join("settings.json").exists());
    }

    /// 旧版把密钥写在 settings.json 里（没有 secrets.json）：搬进库以后密钥在、分成了两条
    #[tokio::test]
    async fn legacy_key_inside_settings_survives() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join("settings.json"), r#"{"autoUpdate": false, "llmBaseUrl": "http://localhost:11434/v1", "llmModel": "qwen", "llmApiKey": "sk-legacy-7777"}"#).unwrap();
        std::fs::write(data.join("queue.json"), b"{ not json").unwrap();
        let core = server(dir.path()).await;
        assert_eq!(core.settings().llm_api_key, "sk-legacy-7777");
        let (settings, secrets) = core.lib.with_db(|db| Ok((get(db, "settings")?.unwrap(), get(db, "secrets")?))).unwrap();
        assert!(!settings.contains("sk-legacy") && secrets.is_some_and(|s| s.contains("sk-legacy-7777")));
        // 读不了的 queue.json 没有搬，照样改名留着
        assert!(core.lib.with_db(|db| get(db, "queue")).unwrap().is_none_or(|q| q.trim_start().starts_with('[')));
        assert!(data.join("queue.json.migrated").exists() && !data.join("queue.json").exists());
    }

    /// 桌面端、命令行照旧用文件，不建 server_state 表
    #[tokio::test]
    async fn desktop_keeps_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let core = Core::open(Options { paths: Paths::portable(dir.path()), sidecar_dir: None, restore: true }).await.unwrap();
        assert_eq!(core.state, State::Files);
        core.patch_settings(&serde_json::json!({"concurrency": 4, "autoUpdate": false})).unwrap();
        core.set_presets(core.presets()).unwrap();
        core.login_mark("bilibili", crate::login::How::Login, None);
        let files = state_files(dir.path());
        for f in ["settings.json", "secrets.json", "presets.json", "logins.json", "queue.json"] {
            assert!(files.iter().any(|x| x == f), "{f} 应该还是文件：{files:?}");
        }
        let has_table = core.lib.with_db(|db| Ok(db.prepare("SELECT 1 FROM sqlite_master WHERE name = 'server_state'")?.exists([])?)).unwrap();
        assert!(!has_table);
    }
}
