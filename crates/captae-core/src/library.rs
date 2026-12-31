//! 素材库：SQLite + FTS5。
//!
//! 下载完成时自动入库，元数据直接来自下载阶段（标题、简介、来源页面），不额外计算。
//! 全文检索覆盖标题、简介、标签、来源站点和字幕文字，界面搜索框和 agent 的
//! `library_query` 用的是同一套查询。

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS assets (
  id           INTEGER PRIMARY KEY,
  kind         TEXT NOT NULL,              -- video / audio / image / page（插件存的网页）/ site（插件复刻的整站）/ subtitle / other
  title        TEXT NOT NULL,
  description  TEXT NOT NULL DEFAULT '',
  source_url   TEXT NOT NULL DEFAULT '',   -- 下载链接
  page_url     TEXT NOT NULL DEFAULT '',   -- 来源页面
  site         TEXT NOT NULL DEFAULT '',   -- YouTube / blender.org …
  uploader     TEXT NOT NULL DEFAULT '',
  path         TEXT NOT NULL UNIQUE,
  format       TEXT NOT NULL DEFAULT '',
  width        INTEGER,
  height       INTEGER,
  duration     REAL,
  size         INTEGER NOT NULL DEFAULT 0,
  thumb        TEXT,
  transcript   TEXT NOT NULL DEFAULT '',   -- 字幕或识别出的文字，参与全文检索
  parent_id    INTEGER REFERENCES assets(id) ON DELETE SET NULL,  -- 转换/剪辑产物指向原素材
  created_at   INTEGER NOT NULL
  -- 后来加的列在 migrate() 里加（老的素材库打开时也加上）：live、category_id、category_by、clip
);
CREATE INDEX IF NOT EXISTS assets_created ON assets(created_at DESC);
CREATE INDEX IF NOT EXISTS assets_kind ON assets(kind);
CREATE INDEX IF NOT EXISTS assets_site ON assets(site);
CREATE TABLE IF NOT EXISTS tags (
  asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
  tag      TEXT NOT NULL,
  PRIMARY KEY (asset_id, tag)
  -- 后来加的列：by（user 用户加的 / ai AI 加的）
);
-- 分类（每条素材最多属于一个）：AI 整理时提议、用户确认，或者用户自己建（categorize.rs）。
-- id 不重复用（AUTOINCREMENT）：等模型回复的时候分类被删、又新建了一个，迟到的结果不会放进新建的那个
CREATE TABLE IF NOT EXISTS categories (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',   -- 一句话说明，界面上显示，也写进给模型的提示词
  sort        INTEGER NOT NULL DEFAULT 0,
  by          TEXT NOT NULL DEFAULT 'user', -- ai：AI 整理时建的（重新整理时可以换掉）/ user：用户建的（不动）
  created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS tags_tag ON tags(tag);
CREATE VIRTUAL TABLE IF NOT EXISTS assets_fts USING fts5(
  title, description, tags, site, transcript,
  tokenize = 'trigram'
);
-- 按素材缓存的小块数据（网站字幕列表等），素材删掉时一起删
CREATE TABLE IF NOT EXISTS asset_cache (
  asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
  key      TEXT NOT NULL,
  value    TEXT NOT NULL,
  at       INTEGER NOT NULL,
  PRIMARY KEY (asset_id, key)
);
-- 逐句字幕（2026-11-30，参考 sdown）：每条素材每种语言一份，搜台词时能知道是哪一句、第几秒。
-- src：platform 网站字幕 / whisper 本地识别 / translated 翻译出来的 / file 旁边已有的字幕文件读进来的。
-- 全文检索用外部内容的 FTS5（文字只存一份），三个触发器同步；删素材时外键连带删掉，触发器跟着删索引
CREATE TABLE IF NOT EXISTS cues (
  id       INTEGER PRIMARY KEY,
  asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
  lang     TEXT NOT NULL DEFAULT '',
  src      TEXT NOT NULL DEFAULT '',
  start_ms INTEGER NOT NULL,
  end_ms   INTEGER NOT NULL,
  text     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS cues_asset ON cues(asset_id, lang, start_ms);
-- 订阅（subs.rs）：关注的频道、播放列表、播客；sub_items 是里面出过的条目（state：old / new / queued / done / failed / skipped）
CREATE TABLE IF NOT EXISTS subs (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  url         TEXT NOT NULL UNIQUE,
  list_key    TEXT UNIQUE,                 -- 网站 + 列表编号（同一个频道换个写法也认得出），读不到编号时是 NULL
  kind        TEXT NOT NULL,               -- channel / playlist / podcast / live（直播间）
  title       TEXT NOT NULL,
  plat        TEXT NOT NULL DEFAULT '',    -- 网站代号（login::site_key）
  thumb       TEXT,
  mode        TEXT NOT NULL DEFAULT 'notify',  -- notify 只提醒 / auto 自动下载
  fmt         TEXT NOT NULL DEFAULT 'best',
  created_at  INTEGER NOT NULL,
  last_check  INTEGER NOT NULL DEFAULT 0,
  fails       INTEGER NOT NULL DEFAULT 0,
  error       TEXT
);
CREATE TABLE IF NOT EXISTS sub_items (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  sub_id    INTEGER NOT NULL REFERENCES subs(id) ON DELETE CASCADE,
  item_key  TEXT NOT NULL,
  url       TEXT NOT NULL,
  title     TEXT NOT NULL,
  dur       TEXT,
  thumb     TEXT,
  seen_at   INTEGER NOT NULL,
  state     TEXT NOT NULL,
  job_id    INTEGER,
  asset_id  INTEGER,
  UNIQUE(sub_id, item_key)
);
CREATE INDEX IF NOT EXISTS sub_items_job ON sub_items(job_id);
CREATE VIRTUAL TABLE IF NOT EXISTS cues_fts USING fts5(text, content = 'cues', content_rowid = 'id', tokenize = 'trigram');
CREATE TRIGGER IF NOT EXISTS cues_ai AFTER INSERT ON cues BEGIN
  INSERT INTO cues_fts(rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER IF NOT EXISTS cues_ad AFTER DELETE ON cues BEGIN
  INSERT INTO cues_fts(cues_fts, rowid, text) VALUES ('delete', old.id, old.text);
END;
CREATE TRIGGER IF NOT EXISTS cues_au AFTER UPDATE ON cues BEGIN
  INSERT INTO cues_fts(cues_fts, rowid, text) VALUES ('delete', old.id, old.text);
  INSERT INTO cues_fts(rowid, text) VALUES (new.id, new.text);
END;
-- 剪辑方案（edl.rs，1.0）：一条素材最多一份，data 是 JSON（结构和版本号见 edl::Edl、docs/DESIGN.md 6.2）；素材删掉时一起删。
-- 表写在这里（CREATE … IF NOT EXISTS），旧库打开时就有；旧版 Captae 不认识这张表，照样能读写素材库
CREATE TABLE IF NOT EXISTS edls (
  asset_id   INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
  version    INTEGER NOT NULL,
  data       TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS agent_calls (
  id        INTEGER PRIMARY KEY,
  at        INTEGER NOT NULL,
  client    TEXT NOT NULL,
  tool      TEXT NOT NULL,
  args      TEXT NOT NULL,
  status    TEXT NOT NULL,     -- run / ok / err
  result    TEXT,
  ms        INTEGER
);
"#;

/// 搜台词的结果（search_cues）：total 句、分布在 assets 个素材里；groups 是前几个素材、每个前几句
#[derive(Debug, Clone, Serialize, Default)]
pub struct CueSearch {
    pub total: usize,
    pub assets: usize,
    pub groups: Vec<CueGroup>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CueGroup {
    pub asset: Asset,
    pub lines: Vec<crate::subtitle::Cue>,
    /// 这个素材里还有几句（没放进 lines 的）
    pub more: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Asset {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub desc: String,
    pub url: String,
    pub page: String,
    /// 来源站点，设计稿里的 `src`
    pub src: String,
    pub uploader: String,
    pub path: PathBuf,
    pub fmt: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(rename = "durS")]
    pub duration: Option<f64>,
    pub bytes: u64,
    pub thumb: Option<PathBuf>,
    pub tags: Vec<String>,
    pub created_at: i64,
    pub parent_id: Option<i64>,
    pub has_transcript: bool,
    /// 录直播录下来的（和它转换、剪辑出来的）：按链接查「下载过没有」时不算
    pub live: bool,
    /// 下载时只下了一段（issue #4，和它转换、剪辑出来的）：不是这个链接的整个视频，按链接查「下载过没有」时不算
    pub clip: bool,
    /// 分类（categories.id），没有就是「未分类」
    pub category_id: Option<i64>,
    /// 分类是谁定的：空 = 还没整理过 / ai / user（用户亲手放的，AI 不再动；放进「未分类」也算）
    pub category_by: String,
    /// `tags` 里哪些是 AI 加的（界面上样子不一样，能一起清掉）
    pub ai_tags: Vec<String>,
    // ---- 展示用派生字段 ----
    pub res: String,
    pub dur: String,
    pub size: String,
    pub when: String,
    pub day: i64,
    pub exists: bool,
    /// M4 加入 Apple Music：加进去过的才有（`asset_cache` 的 `music`，music/mod.rs 的 `MusicAdded`），桌面端详情的音符按它画「加过了」。
    /// 在「音乐」里删掉了这里还在（要问「音乐」才知道），弹窗打开时 `music_prepare` 再核对
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<MusicMark>,
}

/// M4：素材上「加进 Apple Music 过」的记号（只带界面要的两样）
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct MusicMark {
    pub at: i64,
    /// 改放进「自动添加到音乐」文件夹的没有
    pub persistent_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct NewAsset {
    pub kind: String,
    pub title: String,
    pub description: String,
    pub source_url: String,
    pub page_url: String,
    pub site: String,
    pub uploader: String,
    pub path: PathBuf,
    pub format: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration: Option<f64>,
    pub size: u64,
    pub thumb: Option<PathBuf>,
    pub tags: Vec<String>,
    pub parent_id: Option<i64>,
    /// 录直播录下来的：同一个直播链接每次录的是不同的内容，插件、AI 助手查「下载过没有」时跳过它（`find_by_url`）
    pub live: bool,
    /// 下载时只下了一段：不是整个视频，查「下载过没有」时也跳过
    pub clip: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Query {
    /// 关键词：标题、简介、标签、来源、字幕文字（AI 助手常写成 keyword / query，也认）
    #[serde(alias = "keyword", alias = "query")]
    pub q: Option<String>,
    /// video / audio / image / page / site；web 是 page 和 site 一起
    #[serde(alias = "type")]
    pub kind: Option<String>,
    /// 来源站点，如 YouTube
    #[serde(alias = "source")]
    pub site: Option<String>,
    /// 格式，如 MP4
    pub format: Option<String>,
    /// 最近几天
    pub days: Option<i64>,
    /// ISO 日期 YYYY-MM-DD，下载时间不早于
    pub since: Option<String>,
    pub tags: Vec<String>,
    /// 按分类筛（界面用 id）：0 = 未分类
    #[serde(alias = "category_id")]
    pub cat: Option<i64>,
    /// 按分类名筛（AI 助手用名字）
    pub category: Option<String>,
    /// 只要文件已经不在了的（被移走、删掉的）。库里没有记，每次现查盘上
    pub missing: bool,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

/// 分类和它下面有几条素材
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub desc: String,
    pub sort: i64,
    /// ai / user
    pub by: String,
    pub count: u64,
}

/// 整理时挑哪些素材
#[derive(Debug, Clone)]
pub enum Pick {
    /// 用户没亲手定过分类的（重新整理）
    NotByUser,
    /// 未分类、而且不是用户亲手放进未分类的
    Uncategorized,
    /// 还没整理过的（新下载的、上次没分成的）
    Never,
    Ids(Vec<i64>),
}

pub fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        // 小数点跟着界面语言（德文、法文、西班牙文用逗号）
        format!("{} GB", crate::i18n::decimal(b / 1e9, 2))
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b} B")
    }
}

/// AI 助手的一次调用是哪一类：记录按类删旧的（`Library::call_start`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    /// 会改东西的（下载、转换、改标签……）
    Write,
    /// 只读的
    Read,
    /// 没让做的（关了 AI 访问、关了这个功能、没开高级模式）
    Refused,
}

impl CallKind {
    fn code(self) -> &'static str {
        match self {
            CallKind::Write => "w",
            CallKind::Read => "r",
            CallKind::Refused => "x",
        }
    }
}

/// 参数记进调用记录之前把特别长的截短（一段文字最多 2000 字节、一个列表最多 200 项）：记录留得久，不让它把素材库撑大
fn brief(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value as V;
    match v {
        V::String(s) if s.len() > 2000 => V::String(format!("{}…", crate::util::cut_bytes(s, 2000))),
        V::Array(a) => V::Array(a.iter().take(200).map(brief).collect()),
        V::Object(o) => V::Object(o.iter().take(200).map(|(k, v)| (crate::util::cut_bytes(k, 200).to_string(), brief(v))).collect()),
        x => x.clone(),
    }
}

pub struct Library {
    db: Mutex<Connection>,
    /// 最近一次查「文件不在了的」的结果，往后翻页接着用（见 `query_missing`）
    gone: Mutex<Option<Gone>>,
}

/// 文件确实不在了。没有权限、网络盘报错这类「看不了」不算不在，原样报出来：要据此清掉记录，看不清的不能当成没了。
/// （`Asset::exists` 是给界面显示用的，看不了也是 false）
pub(crate) fn is_gone(p: &Path) -> std::io::Result<bool> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match std::fs::metadata(p) {
        Ok(_) => Ok(false),
        // NotADirectory：上一级文件夹没了，同名的位置现在是个文件
        Err(e) if matches!(e.kind(), NotFound | NotADirectory) => Ok(true),
        Err(e) => Err(e),
    }
}

/// 一次「文件不在了的」查出来的全部素材（编号、文件位置），按列表的顺序
struct Gone {
    /// 查的时候的筛选条件（不含分页）
    key: String,
    /// 开始查的时候
    at: std::time::Instant,
    rows: Vec<(i64, PathBuf)>,
}

/// 查过这么久以后再往后翻，就重新看一遍盘
const GONE_FRESH: std::time::Duration = std::time::Duration::from_secs(60);

/// 库正被别的进程用着时最多等多久
const BUSY: std::time::Duration = std::time::Duration::from_secs(5);

impl Library {
    /// 同一个 SQLite 里别的表（订阅 subs.rs）用：拿着连接做一件事
    pub(crate) fn with_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.db.lock().unwrap();
        f(&db)
    }

    pub fn open(path: &Path) -> Result<Self> {
        // 先按「只给自己」建好再交给 SQLite：-wal、-shm 的权限它照着库文件来（2026-12-08 安全扫描 F8）
        let mut o = std::fs::OpenOptions::new();
        o.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let _ = o.open(path);
        for tail in ["", "-wal", "-shm"] {
            let mut p = path.as_os_str().to_owned();
            p.push(tail);
            crate::config::only_mine(Path::new(&p));
        }
        let db = Connection::open(path).with_context(|| crate::tr!("打开素材库失败：{path}", path = path.display()))?;
        db.busy_timeout(BUSY)?;
        Self::set_up(&db)?;
        Ok(Library { db: Mutex::new(db), gone: Mutex::new(None) })
    }

    /// 建表、补列。新库切到 WAL 要独占一下，这时撞上别的进程，SQLite 当场报「database is locked」、不按 busy_timeout 等
    /// （刚装好时桌面端和插件宿主、命令行同时第一次打开就会碰上），所以自己等一会儿再来。这几句都能重复执行
    fn set_up(db: &Connection) -> Result<()> {
        let t0 = std::time::Instant::now();
        loop {
            let r = db.execute_batch(SCHEMA).map_err(anyhow::Error::from).and_then(|_| Self::migrate(db));
            let busy = r.as_ref().err().and_then(|e| e.downcast_ref::<rusqlite::Error>()).and_then(|e| e.sqlite_error_code());
            match busy {
                Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked) if t0.elapsed() < BUSY => std::thread::sleep(std::time::Duration::from_millis(20)),
                _ => return r,
            }
        }
    }

    pub fn memory() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        Self::migrate(&db)?;
        Ok(Library { db: Mutex::new(db), gone: Mutex::new(None) })
    }

    /// 后来加的列：没有就补上（9 月的第一版建的素材库、新建的素材库都走这里）。
    /// 新列都带默认值：退回旧版 Captae 时它照样能读写（旧版的 INSERT 写明了列名，读的时候按列名取，多出来的列不碍事）
    fn migrate(db: &Connection) -> Result<()> {
        let has = |col: &str| -> Result<bool> {
            let mut st = db.prepare("SELECT 1 FROM pragma_table_info('assets') WHERE name = ?1")?;
            Ok(st.exists([col])?)
        };
        // 两个进程同时打开、同时加列时，后加的那个会报「列已经有了」，再看一眼有就行
        let add = |table: &str, col: &str, ddl: &str| -> Result<()> {
            let has = |c: &str| -> Result<bool> {
                let mut st = db.prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name = ?1"))?;
                Ok(st.exists([c])?)
            };
            if !has(col)? {
                if let Err(e) = db.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {ddl}")) {
                    if !has(col)? {
                        return Err(e).context(format!("ALTER TABLE {table} ADD COLUMN {col}"));
                    }
                }
            }
            Ok(())
        };
        // live：录直播录下来的（1）
        if !has("live")? {
            if let Err(e) = db.execute_batch("ALTER TABLE assets ADD COLUMN live INTEGER NOT NULL DEFAULT 0") {
                if !has("live")? {
                    return Err(e).context(crate::tr!("素材库补上 live 列失败"));
                }
            }
        }
        // clip：下载时只下了一段的（1，issue #4）
        add("assets", "clip", "clip INTEGER NOT NULL DEFAULT 0")?;
        // 分类（2026-11-28）：不加外键，删分类时自己把素材放回未分类（delete_category）
        add("assets", "category_id", "category_id INTEGER")?;
        add("assets", "category_by", "category_by TEXT NOT NULL DEFAULT ''")?;
        // 直播间（2026-12-30，live.rs）：现在正在播的是哪一场（没在播是 NULL）；这一场是不是人停的、连着几次没录好、什么时候再试
        add("subs", "live_now", "live_now TEXT")?;
        add("sub_items", "stopped", "stopped INTEGER NOT NULL DEFAULT 0")?;
        add("sub_items", "tries", "tries INTEGER NOT NULL DEFAULT 0")?;
        add("sub_items", "retry_at", "retry_at INTEGER NOT NULL DEFAULT 0")?;
        add("tags", "by", "by TEXT NOT NULL DEFAULT 'user'")?;
        // 这次调用改没改东西（2026-12-22，CallKind）：旧的记录都当改过的留着
        add("agent_calls", "kind", "kind TEXT NOT NULL DEFAULT 'w'")?;
        db.execute_batch("CREATE INDEX IF NOT EXISTS assets_category ON assets(category_id)")?;
        // 搜画面的三张表（帧的向量、每条素材看过没有、开关），见 vision/store.rs
        db.execute_batch(crate::vision::store::SCHEMA)?;
        Ok(())
    }

    /// 全文检索的「标签」那一栏也放分类名和 AI 看封面写的一句描述（asset_cache 的 ai_caption）：搜「设计参考」「日程」都找得到
    fn reindex(db: &Connection, id: i64) -> Result<()> {
        db.execute("DELETE FROM assets_fts WHERE rowid = ?1", [id])?;
        db.execute(
            "INSERT INTO assets_fts(rowid, title, description, tags, site, transcript)
             SELECT a.id, a.title, a.description,
                    trim(COALESCE((SELECT group_concat(tag, ' ') FROM tags WHERE asset_id = a.id), '') || ' ' ||
                         COALESCE((SELECT name FROM categories WHERE id = a.category_id), '') || ' ' ||
                         COALESCE((SELECT value FROM asset_cache WHERE asset_id = a.id AND key = 'ai_caption'), '')),
                    a.site, a.transcript
             FROM assets a WHERE a.id = ?1",
            [id],
        )?;
        Ok(())
    }

    pub fn add(&self, a: &NewAsset) -> Result<i64> {
        let db = self.db.lock().unwrap();
        let now = crate::util::now_ms();
        let path = a.path.display().to_string();
        // 同一路径再次下载：更新元数据，保留原 id 和标签
        let existing: Option<i64> = db.query_row("SELECT id FROM assets WHERE path = ?1", [&path], |r| r.get(0)).optional()?;
        let id = if let Some(id) = existing {
            db.execute(
                "UPDATE assets SET kind=?2, title=?3, description=?4, source_url=?5, page_url=?6, site=?7, uploader=?8, format=?9,
                 width=?10, height=?11, duration=?12, size=?13, thumb=?14, created_at=?15, live=?16, clip=?17 WHERE id=?1",
                params![id, a.kind, a.title, a.description, a.source_url, a.page_url, a.site, a.uploader, a.format, a.width, a.height, a.duration, a.size as i64, a.thumb.as_ref().map(|p| p.display().to_string()), now, a.live, a.clip],
            )?;
            id
        } else {
            db.execute(
                "INSERT INTO assets(kind,title,description,source_url,page_url,site,uploader,path,format,width,height,duration,size,thumb,parent_id,created_at,live,clip)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)",
                params![a.kind, a.title, a.description, a.source_url, a.page_url, a.site, a.uploader, path, a.format, a.width, a.height, a.duration, a.size as i64, a.thumb.as_ref().map(|p| p.display().to_string()), a.parent_id, now, a.live, a.clip],
            )?;
            db.last_insert_rowid()
        };
        for t in &a.tags {
            db.execute("INSERT OR IGNORE INTO tags(asset_id, tag) VALUES (?1, ?2)", params![id, t.trim()])?;
        }
        Self::reindex(&db, id)?;
        Ok(id)
    }

    pub fn set_transcript(&self, id: i64, text: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("UPDATE assets SET transcript = ?2 WHERE id = ?1", params![id, text])?;
        Self::reindex(&db, id)
    }

    pub fn add_tags(&self, id: i64, tags: &[String]) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            // AI 加过的同一个标签，用户再加一次就算用户的（清 AI 标签时留着）
            db.execute("INSERT INTO tags(asset_id, tag, by) VALUES (?1, ?2, 'user') ON CONFLICT(asset_id, tag) DO UPDATE SET by = 'user'", params![id, t])?;
        }
        Self::reindex(&db, id)?;
        Self::tags_of(&db, id)
    }

    pub fn remove_tag(&self, id: i64, tag: &str) -> Result<Vec<String>> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM tags WHERE asset_id = ?1 AND tag = ?2", params![id, tag])?;
        Self::reindex(&db, id)?;
        Self::tags_of(&db, id)
    }

    pub fn set_path(&self, id: i64, p: &Path) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("UPDATE assets SET path = ?2 WHERE id = ?1", params![id, p.display().to_string()])?;
        Ok(())
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM assets WHERE id = ?1", [id])?;
        db.execute("DELETE FROM assets_fts WHERE rowid = ?1", [id])?;
        Ok(())
    }

    fn ai_tags_of(db: &Connection, id: i64) -> Result<Vec<String>> {
        let mut st = db.prepare_cached("SELECT tag FROM tags WHERE asset_id = ?1 AND by = 'ai' ORDER BY rowid")?;
        let v = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    }

    /// M4：加入 Apple Music 的记号（`asset_cache` 的 `music`）；读不出、写坏了都当没加过
    fn music_of(db: &Connection, id: i64) -> Option<MusicMark> {
        let mut st = db.prepare_cached("SELECT value FROM asset_cache WHERE asset_id = ?1 AND key = 'music'").ok()?;
        let v: String = st.query_row([id], |r| r.get(0)).optional().ok()??;
        serde_json::from_str(&v).ok()
    }

    fn tags_of(db: &Connection, id: i64) -> Result<Vec<String>> {
        let mut st = db.prepare_cached("SELECT tag FROM tags WHERE asset_id = ?1 ORDER BY rowid")?;
        let v = st.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(v)
    }

    fn row(db: &Connection, r: &rusqlite::Row) -> rusqlite::Result<Asset> {
        let id: i64 = r.get("id")?;
        let path: String = r.get("path")?;
        let path = PathBuf::from(path);
        let w: Option<u32> = r.get("width")?;
        let h: Option<u32> = r.get("height")?;
        let dur: Option<f64> = r.get("duration")?;
        let size: i64 = r.get("size")?;
        let created: i64 = r.get("created_at")?;
        let transcript: String = r.get("transcript")?;
        let day = (crate::util::now_ms() - created).max(0) / 86_400_000;
        Ok(Asset {
            id,
            kind: r.get("kind")?,
            title: r.get("title")?,
            desc: r.get("description")?,
            url: r.get("source_url")?,
            page: r.get("page_url")?,
            src: r.get("site")?,
            uploader: r.get("uploader")?,
            fmt: r.get("format")?,
            width: w,
            height: h,
            duration: dur,
            bytes: size as u64,
            thumb: r.get::<_, Option<String>>("thumb")?.map(PathBuf::from),
            tags: Self::tags_of(db, id).unwrap_or_default(),
            created_at: created,
            parent_id: r.get("parent_id")?,
            has_transcript: !transcript.is_empty(),
            live: r.get::<_, Option<i64>>("live").ok().flatten().unwrap_or(0) != 0,
            clip: r.get::<_, Option<i64>>("clip").ok().flatten().unwrap_or(0) != 0,
            category_id: r.get::<_, Option<i64>>("category_id").ok().flatten(),
            category_by: r.get::<_, Option<String>>("category_by").ok().flatten().unwrap_or_default(),
            ai_tags: Self::ai_tags_of(db, id).unwrap_or_default(),
            res: match (w, h) {
                (Some(w), Some(h)) => format!("{w}×{h}"),
                _ => "—".into(),
            },
            dur: dur.map(crate::util::clock).unwrap_or_default(),
            size: human_size(size as u64),
            when: crate::util::when(created),
            day,
            // 对象存储下文件不在本地盘上：在不在看库里记的（storage/ 的 server_objects 表）。本地有就不问
            exists: path.exists() || crate::storage::in_object_store(db, &path),
            music: Self::music_of(db, id),
            path,
        })
    }

    pub fn get(&self, id: i64) -> Result<Option<Asset>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached("SELECT * FROM assets WHERE id = ?1")?;
        Ok(st.query_row([id], |r| Self::row(&db, r)).optional()?)
    }

    pub fn by_path(&self, p: &Path) -> Result<Option<Asset>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached("SELECT * FROM assets WHERE path = ?1")?;
        Ok(st.query_row([p.display().to_string()], |r| Self::row(&db, r)).optional()?)
    }

    // ------------------------------------------------------------------ 逐句字幕（搜台词）

    /// 换掉这条素材这种语言的逐句字幕（一个事务）；cues 空就是删掉这一份
    pub fn set_cues(&self, asset_id: i64, lang: &str, src: &str, cues: &[crate::subtitle::Cue]) -> Result<()> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM cues WHERE asset_id = ?1 AND lang = ?2", params![asset_id, lang])?;
        {
            let mut st = tx.prepare_cached("INSERT INTO cues(asset_id, lang, src, start_ms, end_ms, text) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for c in cues.iter().filter(|c| !c.text.trim().is_empty()) {
                st.execute(params![asset_id, lang, src, (c.start * 1000.0).round() as i64, (c.end * 1000.0).round() as i64, c.text.trim()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// 这条素材有哪几种语言的逐句字幕：[(语言, 来源, 句数)]，原文（不是翻译出来的）排前面
    pub fn cue_langs(&self, asset_id: i64) -> Result<Vec<(String, String, i64)>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached(
            "SELECT lang, MIN(src), COUNT(*) FROM cues WHERE asset_id = ?1 GROUP BY lang ORDER BY MIN(src) = 'translated', COUNT(*) DESC",
        )?;
        let rows = st.query_map([asset_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 某条素材的逐句字幕。lang 不给时取原文那一份（cue_langs 的第一个）。回 (语言, 句子)
    pub fn cues(&self, asset_id: i64, lang: Option<&str>) -> Result<(String, Vec<crate::subtitle::Cue>)> {
        let lang = match lang {
            Some(l) => l.to_string(),
            None => match self.cue_langs(asset_id)?.into_iter().next() {
                Some((l, _, _)) => l,
                None => return Ok((String::new(), vec![])),
            },
        };
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached("SELECT start_ms, end_ms, text FROM cues WHERE asset_id = ?1 AND lang = ?2 ORDER BY start_ms")?;
        let rows = st.query_map(params![asset_id, lang], |r| {
            Ok(crate::subtitle::Cue { start: r.get::<_, i64>(0)? as f64 / 1000.0, end: r.get::<_, i64>(1)? as f64 / 1000.0, text: r.get(2)? })
        })?;
        Ok((lang, rows.collect::<rusqlite::Result<_>>()?))
    }

    // ------------------------------------------------------------------ 剪辑方案（edl.rs）

    /// 这条素材存着的剪辑方案（JSON 原文）；没存过是 None
    pub fn edl_get(&self, asset_id: i64) -> Result<Option<String>> {
        let db = self.db.lock().unwrap();
        Ok(db.query_row("SELECT data FROM edls WHERE asset_id = ?1", [asset_id], |r| r.get(0)).optional()?)
    }

    /// 存（换掉原来的那一份）。校验在 edl::set 里做，这里只管写
    pub fn edl_set(&self, asset_id: i64, version: u32, data: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("INSERT OR REPLACE INTO edls(asset_id, version, data, updated_at) VALUES (?1, ?2, ?3, ?4)", params![asset_id, version, data, crate::util::now_ms()])?;
        Ok(())
    }

    /// 标成「不是整个视频」（按剪辑方案导出的结果）：按链接查「下载过没有」时不算
    pub fn mark_clip(&self, id: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("UPDATE assets SET clip = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn edl_delete(&self, asset_id: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("DELETE FROM edls WHERE asset_id = ?1", [asset_id])?;
        Ok(())
    }

    /// 有文字稿、还没有逐句字幕的素材（旧素材回填用；不含网页、整站）
    pub fn without_cues(&self, limit: usize) -> Result<Vec<Asset>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached(
            "SELECT * FROM assets a WHERE a.transcript != '' AND a.kind IN ('video', 'audio')
               AND NOT EXISTS (SELECT 1 FROM cues c WHERE c.asset_id = a.id)
               AND NOT EXISTS (SELECT 1 FROM asset_cache k WHERE k.asset_id = a.id AND k.key = 'cues_backfill')
             ORDER BY a.created_at DESC LIMIT ?1",
        )?;
        let rows = st.query_map([limit as i64], |r| Self::row(&db, r))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 搜台词：哪些素材的哪几句话里有这几个字。3 个字以上走全文检索（短语匹配），不到 3 个字（中文两个字的词很常见）退回 LIKE。
    /// 按素材分组、素材按入库时间倒序；每个素材取前 per 句（按时间），另报这个素材还有几句；最多 max_assets 个素材。
    /// 命中的句子最多看 5000 句（常见的字也不至于把整张表读出来），total 是看到的句数
    pub fn search_cues(&self, q: &str, per: usize, max_assets: usize) -> Result<CueSearch> {
        self.search_cues_in(q, None, per, max_assets)
    }

    /// 同上，kind 给了时只搜这一类素材（video / audio）。同一条素材同一时刻原文和译文都搜到时只算一句（原文那句）
    pub fn search_cues_in(&self, q: &str, kind: Option<&str>, per: usize, max_assets: usize) -> Result<CueSearch> {
        let text = q.trim();
        let mut out = CueSearch::default();
        if text.is_empty() {
            return Ok(out);
        }
        let hits: Vec<(i64, i64, i64, String)> = {
            let db = self.db.lock().unwrap();
            let base = "SELECT c.asset_id, c.start_ms, c.end_ms, c.text FROM cues c JOIN assets a ON a.id = c.asset_id";
            let order = " ORDER BY a.created_at DESC, c.asset_id, c.start_ms, c.src = 'translated' LIMIT 5000";
            let (cond, arg) = if text.chars().count() >= 3 {
                ("c.id IN (SELECT rowid FROM cues_fts WHERE cues_fts MATCH ?1)", format!("\"{}\"", text.replace('"', "\"\"")))
            } else {
                ("c.text LIKE ?1 ESCAPE '\\'", format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")))
            };
            let only = if kind.is_some() { " AND a.kind = ?2" } else { "" };
            let mut st = db.prepare_cached(&format!("{base} WHERE {cond}{only}{order}"))?;
            let map = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
            let rows: Vec<(i64, i64, i64, String)> = match kind {
                Some(k) => st.query_map(params![arg, k], map)?.collect::<rusqlite::Result<_>>()?,
                None => st.query_map([arg], map)?.collect::<rusqlite::Result<_>>()?,
            };
            // 同一条素材同一时刻的几句（原文和译文）只留第一句（排序让原文在前）
            let mut out: Vec<(i64, i64, i64, String)> = Vec::with_capacity(rows.len());
            for h in rows {
                if out.last().is_some_and(|l| l.0 == h.0 && l.1 == h.1) {
                    continue;
                }
                out.push(h);
            }
            out
        };
        out.total = hits.len();
        let mut i = 0;
        while i < hits.len() {
            let id = hits[i].0;
            let mut j: usize = i;
            while j < hits.len() && hits[j].0 == id {
                j += 1;
            }
            out.assets += 1;
            if out.groups.len() < max_assets {
                if let Some(a) = self.get(id)? {
                    let lines = hits[i..j]
                        .iter()
                        .take(per)
                        .map(|h| crate::subtitle::Cue { start: h.1 as f64 / 1000.0, end: h.2 as f64 / 1000.0, text: h.3.clone() })
                        .collect();
                    out.groups.push(CueGroup { asset: a, lines, more: (j - i).saturating_sub(per) as usize });
                }
            }
            i = j;
        }
        Ok(out)
    }

    pub fn transcript(&self, id: i64) -> Result<String> {
        let db = self.db.lock().unwrap();
        Ok(db.query_row("SELECT transcript FROM assets WHERE id = ?1", [id], |r| r.get(0))?)
    }

    pub fn query(&self, q: &Query) -> Result<(Vec<Asset>, u64)> {
        let db = self.db.lock().unwrap();
        let mut sql = String::from(" FROM assets a WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![];
        if let Some(text) = q.q.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            // trigram 分词要求至少 3 个字符；短词退回 LIKE
            if text.chars().count() >= 3 {
                sql.push_str(" AND a.id IN (SELECT rowid FROM assets_fts WHERE assets_fts MATCH ?)");
                args.push(Box::new(format!("\"{}\"", text.replace('"', "\"\""))));
            } else {
                // 不到 3 个字也查字幕（1.0）：3 个字以上的全文检索里有文字稿那一栏，原来这一路没有，中文两个字的词（很常见）搜不到字幕里说过它的素材。
                // 逐句字幕（cues）和文字稿（transcript）都查：有的旧素材只有文字稿、没有逐句。两处都要扫表，耗时见 DESIGN 6.0
                sql.push_str(
                    " AND (a.title LIKE ? OR a.description LIKE ? OR a.site LIKE ? OR a.id IN (SELECT asset_id FROM tags WHERE tag LIKE ?)
                      OR a.category_id IN (SELECT id FROM categories WHERE name LIKE ?) OR a.id IN (SELECT asset_id FROM asset_cache WHERE key = 'ai_caption' AND value LIKE ?)
                      OR a.transcript LIKE ? ESCAPE '\\' OR a.id IN (SELECT asset_id FROM cues WHERE text LIKE ? ESCAPE '\\'))",
                );
                let like = format!("%{text}%");
                for _ in 0..6 {
                    args.push(Box::new(like.clone()));
                }
                // 字幕这两处转义通配符（和搜台词 search_cues_in 一样）：搜「%」不该把有字幕的素材全搜出来
                let escaped = format!("%{}%", text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
                for _ in 0..2 {
                    args.push(Box::new(escaped.clone()));
                }
            }
        }
        // web：插件存的网页（page）和复刻的整站（site）一起
        if let Some(k) = &q.kind {
            if k == "web" {
                sql.push_str(" AND a.kind IN ('page', 'site')");
            } else {
                sql.push_str(" AND a.kind = ?");
                args.push(Box::new(k.clone()));
            }
        }
        if let Some(s) = &q.site {
            sql.push_str(" AND lower(a.site) = lower(?)");
            args.push(Box::new(s.clone()));
        }
        if let Some(f) = &q.format {
            sql.push_str(" AND upper(a.format) = upper(?)");
            args.push(Box::new(f.clone()));
        }
        if let Some(d) = q.days {
            sql.push_str(" AND a.created_at >= ?");
            args.push(Box::new(crate::util::now_ms() - d * 86_400_000));
        }
        if let Some(s) = &q.since {
            if let Ok(d) = time::Date::parse(s, &time::macros::format_description!("[year]-[month]-[day]")) {
                let ts = d.midnight().assume_utc().unix_timestamp() * 1000;
                sql.push_str(" AND a.created_at >= ?");
                args.push(Box::new(ts));
            }
        }
        for t in &q.tags {
            sql.push_str(" AND a.id IN (SELECT asset_id FROM tags WHERE tag = ?)");
            args.push(Box::new(t.clone()));
        }
        match q.cat {
            Some(0) => sql.push_str(" AND a.category_id IS NULL"),
            Some(c) => {
                sql.push_str(" AND a.category_id = ?");
                args.push(Box::new(c));
            }
            None => {}
        }
        if let Some(name) = q.category.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            sql.push_str(" AND a.category_id IN (SELECT id FROM categories WHERE lower(name) = lower(?))");
            args.push(Box::new(name.to_string()));
        }
        if q.missing {
            return self.query_missing(db, &sql, &args, q);
        }
        let total: u64 = {
            let mut st = db.prepare(&format!("SELECT count(*){sql}"))?;
            st.query_row(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), |r| r.get::<_, i64>(0))? as u64
        };
        sql.push_str(" ORDER BY a.created_at DESC LIMIT ? OFFSET ?");
        args.push(Box::new(q.limit.unwrap_or(200).min(1000)));
        args.push(Box::new(q.offset.unwrap_or(0)));
        let mut st = db.prepare(&format!("SELECT a.*{sql}"))?;
        let rows = st.query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), |r| Self::row(&db, r))?;
        Ok((rows.collect::<rusqlite::Result<Vec<_>>>()?, total))
    }

    /// `query` 的「只要文件已经不在了的」：别的条件照旧用 SQL 筛，再逐个看文件在不在，最后才分页（总数也是看完才知道）。
    /// 看盘的时候不占着素材库的锁：几千条、又是机械盘或网络盘时要一会儿，别的读写不该跟着等。
    /// 第一页每次都现查；往后翻的几页条件一样、又没隔多久，就用第一页查出来的，不为每一页把整库的文件再看一遍
    fn query_missing(&self, db: std::sync::MutexGuard<'_, Connection>, sql: &str, args: &[Box<dyn rusqlite::ToSql>], q: &Query) -> Result<(Vec<Asset>, u64)> {
        let key = serde_json::to_string(&Query { limit: None, offset: None, ..q.clone() })?;
        let from = q.offset.unwrap_or(0) as usize;
        let page = |db: &Connection, rows: &[(i64, PathBuf)]| -> Result<Vec<Asset>> {
            // 位置也要对得上：编号会重用，查完以后去掉了一条、又新下了一个，新的可能正好拿到这个编号
            let mut st = db.prepare_cached("SELECT * FROM assets WHERE id = ?1 AND path = ?2")?;
            let limit = q.limit.unwrap_or(200).min(1000) as usize;
            let mut page = vec![];
            // 查完以后又从素材库里去掉了的跳过，往后接着取满这一页：只有后面真没有了才会是空页（界面读到空页就停）
            for (id, path) in rows.iter().skip(from) {
                if page.len() == limit {
                    break;
                }
                page.extend(st.query_row(params![id, path.to_string_lossy()], |r| Self::row(db, r)).optional()?);
            }
            Ok(page)
        };
        if from > 0 {
            if let Some(g) = self.gone.lock().unwrap().as_ref().filter(|g| g.key == key && g.at.elapsed() < GONE_FRESH) {
                return Ok((page(&db, &g.rows)?, g.rows.len() as u64));
            }
        }
        let at = std::time::Instant::now();
        let all: Vec<(i64, PathBuf)> = {
            let mut st = db.prepare(&format!("SELECT a.id, a.path{sql} ORDER BY a.created_at DESC"))?;
            let rows = st.query_map(rusqlite::params_from_iter(args.iter().map(|b| b.as_ref())), |r| Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?))))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        drop(db);
        let mut gone: Vec<(i64, PathBuf)> = all.into_iter().filter(|(_, p)| is_gone(p).unwrap_or(false)).collect();
        let db = self.db.lock().unwrap();
        gone.retain(|(_, p)| !crate::storage::in_object_store(&db, p));
        let out = (page(&db, &gone)?, gone.len() as u64);
        // 同样条件的两次同时在查：留开始得晚的那一次，慢的旧结果不盖掉新的
        let mut kept = self.gone.lock().unwrap();
        if !kept.as_ref().is_some_and(|g| g.key == key && g.at > at) {
            *kept = Some(Gone { key, at, rows: gone });
        }
        Ok(out)
    }

    /// 筛选条上的「来源」按钮
    pub fn sites(&self) -> Result<Vec<(String, u64)>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare("SELECT site, count(*) FROM assets WHERE site != '' GROUP BY site ORDER BY count(*) DESC")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// 筛选条上的「标签」，按使用次数排
    pub fn tags(&self) -> Result<Vec<(String, u64)>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare("SELECT tag, count(*) FROM tags GROUP BY tag ORDER BY count(*) DESC, tag")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// 读缓存：返回 (内容, 写入时间 ms)
    pub fn cache_get(&self, id: i64, key: &str) -> Result<Option<(String, i64)>> {
        let db = self.db.lock().unwrap();
        Ok(db.query_row("SELECT value, at FROM asset_cache WHERE asset_id = ?1 AND key = ?2", params![id, key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    pub fn cache_set(&self, id: i64, key: &str, value: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("INSERT OR REPLACE INTO asset_cache(asset_id, key, value, at) VALUES (?1, ?2, ?3, ?4)", params![id, key, value, crate::util::now_ms()])?;
        Ok(())
    }

    pub fn count(&self) -> Result<u64> {
        let db = self.db.lock().unwrap();
        Ok(db.query_row("SELECT count(*) FROM assets", [], |r| r.get::<_, i64>(0))? as u64)
    }

    // ---- 分类 ----
    // 读写都在 `Tx` 上（同一个连接）；下面这些是一次只做一件事的简写，每件事自己一个事务。
    // 要几件事一起成、一起不成的（「用 AI 整理」确认时），用 `write`。

    /// 一组改动放在一个事务里，中间出错全部退回（「用 AI 整理」确认时建分类、删分类、放素材、加标签，见 categorize.rs）。
    /// IMMEDIATE：一开始就拿写锁，命令行、MCP 进程同时在改时，读到的和写下去的是同一个状态
    pub fn write<T>(&self, f: impl FnOnce(&Tx<'_>) -> Result<T>) -> Result<T> {
        let mut db = self.db.lock().unwrap();
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let r = f(&Tx { db: &tx })?;
        tx.commit()?;
        Ok(r)
    }

    /// 全部分类（按排序），各带几条素材；第二个值是未分类的条数
    pub fn categories(&self) -> Result<(Vec<Category>, u64)> {
        let db = self.db.lock().unwrap();
        Tx { db: &db }.categories()
    }

    /// 建一个分类；同名的（不分大小写）已经有了就用它。返回 id
    pub fn add_category(&self, name: &str, desc: &str, by: &str) -> Result<i64> {
        self.write(|t| t.add_category(name, desc, by))
    }

    /// 改名、改说明（None 不改）。用户改过的分类算用户的，以后重新整理也留着
    pub fn update_category(&self, id: i64, name: Option<&str>, desc: Option<&str>, by: Option<&str>) -> Result<()> {
        self.write(|t| t.update_category(id, name, desc, by))
    }

    /// 删掉分类，里面的素材放回未分类（谁放的照旧记着：用户亲手放的不会被自动整理拿走）
    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.write(|t| t.delete_category(id))
    }

    /// 把 from 合并进 into：素材挪过去，from 删掉
    pub fn merge_category(&self, from: i64, into: i64) -> Result<()> {
        self.write(|t| t.merge_category(from, into))
    }

    /// 按给的顺序排（没列到的排在后面）
    pub fn reorder_categories(&self, ids: &[i64]) -> Result<()> {
        self.write(|t| t.reorder_categories(ids))
    }

    /// 放进分类（None = 未分类）。by：user 用户亲手放的 / ai。分类已经不在了就报错，一条也不放
    pub fn set_category(&self, ids: &[i64], cat: Option<i64>, by: &str) -> Result<()> {
        self.write(|t| t.set_category(ids, cat, by))
    }

    /// 换掉这条素材上 AI 加的标签（用户加的不动；和用户的同名的不再加）
    pub fn set_ai_tags(&self, id: i64, tags: &[String]) -> Result<()> {
        self.write(|t| t.set_ai_tags(id, tags))
    }

    /// 清掉所有 AI 加的标签，返回清了几个
    pub fn clear_ai_tags(&self) -> Result<u64> {
        let db = self.db.lock().unwrap();
        let ids: Vec<i64> = db.prepare("SELECT DISTINCT asset_id FROM tags WHERE by = 'ai'")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let n = db.execute("DELETE FROM tags WHERE by = 'ai'", [])?;
        for id in ids {
            Self::reindex(&db, id)?;
        }
        Ok(n as u64)
    }

    /// 整理时要看的素材（新的在前）
    pub fn pick(&self, p: &Pick) -> Result<Vec<Asset>> {
        let db = self.db.lock().unwrap();
        let (cond, ids): (&str, Vec<i64>) = match p {
            Pick::NotByUser => ("category_by != 'user'", vec![]),
            Pick::Uncategorized => ("category_id IS NULL AND category_by != 'user'", vec![]),
            Pick::Never => ("category_by = ''", vec![]),
            Pick::Ids(v) => ("1=1", v.clone()),
        };
        let mut out = vec![];
        if let Pick::Ids(_) = p {
            let mut st = db.prepare_cached("SELECT * FROM assets WHERE id = ?1")?;
            for id in ids {
                if let Some(a) = st.query_row([id], |r| Self::row(&db, r)).optional()? {
                    out.push(a);
                }
            }
            return Ok(out);
        }
        let mut st = db.prepare(&format!("SELECT * FROM assets WHERE {cond} ORDER BY created_at DESC"))?;
        let v = st.query_map([], |r| Self::row(&db, r))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// 用户亲手放进分类的最近几条：带进给模型的提示词当例子
    pub fn user_examples(&self, limit: u32) -> Result<Vec<(Asset, String)>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare(
            "SELECT a.*, c.name AS cat_name FROM assets a JOIN categories c ON c.id = a.category_id WHERE a.category_by = 'user' ORDER BY a.created_at DESC LIMIT ?1",
        )?;
        let v = st.query_map([limit], |r| Ok((Self::row(&db, r)?, r.get::<_, String>("cat_name")?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// 用户亲手定过分类的素材：(素材 id, 分类 id，放进未分类的是 None)
    pub fn user_filed(&self) -> Result<Vec<(i64, Option<i64>)>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached("SELECT id, category_id FROM assets WHERE category_by = 'user'")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    /// 写缓存并更新全文检索（AI 看封面写的描述也要能搜到）
    pub fn cache_set_indexed(&self, id: i64, key: &str, value: &str) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("INSERT OR REPLACE INTO asset_cache(asset_id, key, value, at) VALUES (?1, ?2, ?3, ?4)", params![id, key, value, crate::util::now_ms()])?;
        Self::reindex(&db, id)
    }

    // ---- Agent 调用记录 ----
    /// 三类各删各的，一类再多也挤不掉另一类（2026-12-08 安全扫描 F23：原来一起只留最近 500 条，AI 助手做完一件事再查 500 次素材库，
    /// 或者用户关了访问以后接着敲，那件事就从「最近做了什么」里消失了）：
    /// 会改东西的 30 天以内都留、再早的留最近 500 条，一共不超过 5000 条；只读的留最近 500 条；没让做的留最近 200 条
    pub fn call_start(&self, client: &str, tool: &str, args: &serde_json::Value, kind: CallKind) -> Result<i64> {
        let db = self.db.lock().unwrap();
        db.execute(
            "INSERT INTO agent_calls(at, client, tool, args, status, kind) VALUES (?1, ?2, ?3, ?4, 'run', ?5)",
            params![crate::util::now_ms(), client, tool, brief(args).to_string(), kind.code()],
        )?;
        let id = db.last_insert_rowid();
        let trim = |keep: i64, before: i64| {
            db.execute(
                "DELETE FROM agent_calls WHERE kind = ?1 AND at < ?3 AND id <= (SELECT id FROM agent_calls WHERE kind = ?1 ORDER BY id DESC LIMIT 1 OFFSET ?2)",
                params![kind.code(), keep, before],
            )
        };
        match kind {
            CallKind::Write => {
                trim(500, crate::util::now_ms() - 30 * 86_400_000)?;
                trim(5000, i64::MAX)?;
            }
            CallKind::Read => _ = trim(500, i64::MAX)?,
            CallKind::Refused => _ = trim(200, i64::MAX)?,
        }
        Ok(id)
    }

    /// 上次退出时还没做完的调用，标成出错，不然日志里会一直转圈。
    pub fn interrupt_running_calls(&self) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute(
            "UPDATE agent_calls SET status = 'err', result = ?1 WHERE status = 'run'",
            params![serde_json::json!({"error": "INTERRUPTED", "message": crate::tr!("Captae 关闭时这次调用还没做完")}).to_string()],
        )?;
        Ok(())
    }

    pub fn call_end(&self, id: i64, ok: bool, result: &serde_json::Value, ms: i64) -> Result<()> {
        let db = self.db.lock().unwrap();
        db.execute("UPDATE agent_calls SET status = ?2, result = ?3, ms = ?4 WHERE id = ?1", params![id, if ok { "ok" } else { "err" }, result.to_string(), ms])?;
        Ok(())
    }

    /// 最近 `limit` 条，另外带上会改东西的最近 `limit` 条（后面查了很多次也看得到前面改过什么）
    pub fn calls(&self, limit: u32) -> Result<Vec<crate::agent::CallRecord>> {
        let db = self.db.lock().unwrap();
        let mut st = db.prepare(
            "SELECT id, at, client, tool, args, status, result, ms, kind FROM agent_calls
             WHERE id IN (SELECT id FROM agent_calls ORDER BY id DESC LIMIT ?1) OR id IN (SELECT id FROM agent_calls WHERE kind = 'w' ORDER BY id DESC LIMIT ?1)
             ORDER BY id DESC",
        )?;
        let v = st
            .query_map([limit], |r| {
                Ok(crate::agent::CallRecord {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    who: r.get(2)?,
                    tool: r.get(3)?,
                    args: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or_default(),
                    st: r.get(5)?,
                    res: r.get::<_, Option<String>>(6)?.and_then(|s| serde_json::from_str(&s).ok()),
                    ms: r.get(7)?,
                    wrote: r.get::<_, String>(8)? == "w",
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    }

    // ---- 浏览器插件：下载前查一下是不是已经下过 ----
    /// 按下载链接找素材；`page` 为真时，来源页面等于这个链接的视频也算。
    /// 原始下载优先于转换/剪辑的产物，文件已经不在的跳过。
    /// 录直播录下来的不算（`live`）：直播频道的链接每次录的是不同的内容，不能说「下载过了」。
    /// 下载时只下了一段的也不算（`clip`）：那只是这个视频的一段，插件不该说「下载过了」，发给 AI 也不该拿它当整个视频。
    /// 存下的网页、复刻的整站（`page`、`site`）也不算：它们的来源就是网页地址，算进来插件会对这个网页上的视频说「下载过了」。
    /// 调用方（插件查重、按网址下字幕、发给 AI）要的都是下载下来的媒体
    pub fn find_by_url(&self, url: &str, page: bool) -> Result<Option<Asset>> {
        let url = url.split('#').next().unwrap_or(url).trim();
        if url.is_empty() {
            return Ok(None);
        }
        let db = self.db.lock().unwrap();
        let mut st = db.prepare_cached(
            "SELECT * FROM assets WHERE (source_url = ?1 OR (?2 AND page_url = ?1 AND kind = 'video')) AND live = 0 AND clip = 0 AND kind NOT IN ('page', 'site')
             ORDER BY parent_id IS NOT NULL, created_at DESC LIMIT 20",
        )?;
        let rows = st.query_map(params![url, page], |r| Self::row(&db, r))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows.into_iter().find(|a| a.exists))
    }
}

/// 分类的读写，在同一个连接上做。经 `Library::write` 拿到的在一个事务里
pub struct Tx<'a> {
    db: &'a Connection,
}

impl Tx<'_> {
    pub fn categories(&self) -> Result<(Vec<Category>, u64)> {
        let mut st = self.db.prepare_cached(
            "SELECT c.id, c.name, c.description, c.sort, c.by, (SELECT count(*) FROM assets a WHERE a.category_id = c.id) FROM categories c ORDER BY c.sort, c.id",
        )?;
        let v = st
            .query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, desc: r.get(2)?, sort: r.get(3)?, by: r.get(4)?, count: r.get::<_, i64>(5)? as u64 }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let none: i64 = self.db.query_row("SELECT count(*) FROM assets WHERE category_id IS NULL", [], |r| r.get(0))?;
        Ok((v, none as u64))
    }

    pub fn category_exists(&self, id: i64) -> Result<bool> {
        Ok(self.db.prepare_cached("SELECT 1 FROM categories WHERE id = ?1")?.exists([id])?)
    }

    /// 放着用户亲手放的素材的分类
    pub fn user_held(&self) -> Result<HashSet<i64>> {
        let mut st = self.db.prepare_cached("SELECT DISTINCT category_id FROM assets WHERE category_by = 'user' AND category_id IS NOT NULL")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<HashSet<i64>>>()?;
        Ok(v)
    }

    pub fn add_category(&self, name: &str, desc: &str, by: &str) -> Result<i64> {
        let name = name.trim();
        anyhow::ensure!(!name.is_empty(), crate::tr!("分类名不能是空的"));
        if let Some(id) = self.db.query_row("SELECT id FROM categories WHERE lower(name) = lower(?1)", [name], |r| r.get::<_, i64>(0)).optional()? {
            return Ok(id);
        }
        let sort: i64 = self.db.query_row("SELECT COALESCE(max(sort), 0) + 1 FROM categories", [], |r| r.get(0))?;
        self.db.execute(
            "INSERT INTO categories(name, description, sort, by, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, desc.trim(), sort, by, crate::util::now_ms()],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn update_category(&self, id: i64, name: Option<&str>, desc: Option<&str>, by: Option<&str>) -> Result<()> {
        if let Some(n) = name.map(str::trim) {
            anyhow::ensure!(!n.is_empty(), crate::tr!("分类名不能是空的"));
            let clash: Option<i64> = self.db.query_row("SELECT id FROM categories WHERE lower(name) = lower(?1) AND id != ?2", params![n, id], |r| r.get(0)).optional()?;
            anyhow::ensure!(clash.is_none(), crate::tr!("已经有叫「{name}」的分类了", name = n));
            self.db.execute("UPDATE categories SET name = ?2 WHERE id = ?1", params![id, n])?;
        }
        if let Some(d) = desc {
            self.db.execute("UPDATE categories SET description = ?2 WHERE id = ?1", params![id, d.trim()])?;
        }
        if let Some(b) = by {
            self.db.execute("UPDATE categories SET by = ?2 WHERE id = ?1", params![id, b])?;
        }
        if name.is_some() {
            self.reindex_category(id)?;
        }
        Ok(())
    }

    fn reindex_category(&self, id: i64) -> Result<()> {
        let ids: Vec<i64> = self.db.prepare("SELECT id FROM assets WHERE category_id = ?1")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for a in ids {
            Library::reindex(self.db, a)?;
        }
        Ok(())
    }

    pub fn delete_category(&self, id: i64) -> Result<()> {
        let ids: Vec<i64> = self.db.prepare("SELECT id FROM assets WHERE category_id = ?1")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        self.db.execute("UPDATE assets SET category_id = NULL WHERE category_id = ?1", [id])?;
        self.db.execute("DELETE FROM categories WHERE id = ?1", [id])?;
        for a in ids {
            Library::reindex(self.db, a)?;
        }
        Ok(())
    }

    pub fn merge_category(&self, from: i64, into: i64) -> Result<()> {
        anyhow::ensure!(from != into, "same category");
        // 要并进去的那个已经被删了：不挪，免得素材挂在一个不存在的分类上（哪个分类、未分类里都看不到）
        anyhow::ensure!(self.category_exists(into)?, crate::tr!("这个分类已经不在了"));
        self.db.execute("UPDATE assets SET category_id = ?2 WHERE category_id = ?1", params![from, into])?;
        self.db.execute("DELETE FROM categories WHERE id = ?1", [from])?;
        self.reindex_category(into)
    }

    pub fn reorder_categories(&self, ids: &[i64]) -> Result<()> {
        for (i, id) in ids.iter().enumerate() {
            self.db.execute("UPDATE categories SET sort = ?2 WHERE id = ?1", params![id, i as i64 + 1])?;
        }
        Ok(())
    }

    pub fn set_category(&self, ids: &[i64], cat: Option<i64>, by: &str) -> Result<()> {
        if let Some(c) = cat {
            anyhow::ensure!(self.category_exists(c)?, crate::tr!("这个分类已经不在了"));
        }
        for id in ids {
            self.db.execute("UPDATE assets SET category_id = ?2, category_by = ?3 WHERE id = ?1", params![id, cat, by])?;
            Library::reindex(self.db, *id)?;
        }
        Ok(())
    }

    fn replace_ai_tags(&self, id: i64, tags: &[String]) -> Result<()> {
        self.db.execute("DELETE FROM tags WHERE asset_id = ?1 AND by = 'ai'", [id])?;
        for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
            self.db.execute("INSERT OR IGNORE INTO tags(asset_id, tag, by) VALUES (?1, ?2, 'ai')", params![id, t])?;
        }
        Ok(())
    }

    pub fn set_ai_tags(&self, id: i64, tags: &[String]) -> Result<()> {
        self.replace_ai_tags(id, tags)?;
        Library::reindex(self.db, id)
    }

    /// AI 归类的结果写进去：分类和 AI 标签一起换。返回写了没有。
    /// 素材删了、等回复的这段时间里用户亲手放过了（user）、要放进的分类已经不在了，都不写（留着下次再归）
    pub fn file_ai(&self, id: i64, cat: Option<i64>, tags: &[String]) -> Result<bool> {
        let by: Option<String> = self.db.query_row("SELECT category_by FROM assets WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        if by.as_deref().is_none_or(|b| b == "user") {
            return Ok(false);
        }
        if let Some(c) = cat {
            if !self.category_exists(c)? {
                return Ok(false);
            }
        }
        self.db.execute("UPDATE assets SET category_id = ?2, category_by = 'ai' WHERE id = ?1", params![id, cat])?;
        self.replace_ai_tags(id, tags)?;
        Library::reindex(self.db, id)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lib() -> Library {
        let l = Library::memory().unwrap();
        let a = |title: &str, kind: &str, site: &str, path: &str, tags: &[&str]| NewAsset {
            kind: kind.into(),
            title: title.into(),
            description: format!("{title} description"),
            site: site.into(),
            path: path.into(),
            format: "MP4".into(),
            size: 612_000_000,
            duration: Some(888.0),
            width: Some(1920),
            height: Some(818),
            tags: tags.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };
        l.add(&a("Sintel · Open Movie", "video", "YouTube", "/m/Sintel.mp4", &["短片", "奇幻"])).unwrap();
        l.add(&a("Tears of Steel", "video", "blender.org", "/m/tos.mp4", &["科幻"])).unwrap();
        l.add(&a("Sintel 原声", "audio", "YouTube", "/m/Sintel.mp3", &["配乐"])).unwrap();
        l
    }


    /// 刚装好时几个进程（桌面端、插件宿主、命令行）同时第一次打开同一个新库：都要打得开
    #[test]
    fn many_open_a_new_library_at_once() {
        for round in 0..15 {
            let dir = std::env::temp_dir().join(format!("captae-lib-open-{}-{round}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let (path, gate) = (dir.join("library.sqlite"), std::sync::Barrier::new(8));
            std::thread::scope(|s| {
                let all: Vec<_> = (0..8).map(|_| s.spawn(|| { gate.wait(); Library::open(&path).map(|_| ()) })).collect();
                for t in all {
                    t.join().unwrap().unwrap_or_else(|e| panic!("第 {round} 轮：{e:#}"));
                }
            });
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// 调用记录：只读的、没让做的再多，也挤不掉做过的事（安全扫描 F23）
    #[test]
    fn calls_rotate_by_kind() {
        let l = Library::memory().unwrap();
        let args = serde_json::json!({"url": "https://a.com/v", "text": "长".repeat(5000)});
        let did = l.call_start("agent", "captae.download", &args, CallKind::Write).unwrap();
        for _ in 0..700 {
            l.call_start("agent", "captae.library.query", &serde_json::json!({}), CallKind::Read).unwrap();
            l.call_start("agent", "captae.download", &serde_json::json!({}), CallKind::Refused).unwrap();
        }
        let count = |k: &str| l.with_db(|db| Ok(db.query_row("SELECT COUNT(*) FROM agent_calls WHERE kind = ?1", [k], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!((count("w"), count("r"), count("x")), (1, 500, 200));
        let v = l.calls(100).unwrap();
        assert_eq!((v.len(), v.last().unwrap().id, v.last().unwrap().wrote), (101, did, true));
        assert_eq!(v.last().unwrap().args["url"], "https://a.com/v");
        assert!(v.last().unwrap().args["text"].as_str().unwrap().len() < 2100);
        // 会改东西的：30 天以内的都留，再早的只留最近 500 条
        for _ in 0..600 {
            l.call_start("agent", "captae.library.add_tag", &serde_json::json!({}), CallKind::Write).unwrap();
        }
        assert_eq!(count("w"), 601);
        l.with_db(|db| Ok(db.execute("UPDATE agent_calls SET at = at - 31 * 86400000 WHERE kind = 'w'", [])?)).unwrap();
        l.call_start("agent", "captae.library.add_tag", &serde_json::json!({}), CallKind::Write).unwrap();
        assert_eq!(count("w"), 500);
    }    #[test]
    fn cues_search_and_sync() {
        use crate::subtitle::Cue;
        let l = lib();
        let c = |s: f64, t: &str| Cue { start: s, end: s + 3.0, text: t.into() };
        // 1 是 Sintel（先入库）、2 是 Tears of Steel
        l.set_cues(1, "zh", "platform", &[c(40.0, "我在找一条龙，小小的"), c(212.0, "她背着刀穿过雪山"), c(488.0, "龙往北边的山谷飞去了"), c(760.0, "洞穴深处传来龙的叫声"), c(800.0, "")]).unwrap();
        l.set_cues(2, "en", "whisper", &[c(55.0, "the old church is our lab now"), c(301.0, "if the robots win there is no tomorrow")]).unwrap();
        // 空的一句不存；按时间读回来
        let (lang, got) = l.cues(1, None).unwrap();
        assert_eq!((lang.as_str(), got.len(), got[0].start), ("zh", 4, 40.0));
        // 两个字：LIKE；每个素材取前 3 句，另报还有几句
        let r = l.search_cues("龙", 3, 50).unwrap();
        assert_eq!((r.total, r.assets, r.groups.len()), (3, 1, 1));
        let r = l.search_cues("北边", 3, 50).unwrap();
        assert_eq!((r.total, r.groups[0].lines[0].start), (1, 488.0));
        let r = l.search_cues("找一条龙", 2, 50).unwrap();
        assert_eq!(r.groups[0].lines[0].text, "我在找一条龙，小小的");
        // 三个字以上：全文检索（不分大小写），引号不出错
        let r = l.search_cues("ROBOTS win", 3, 50).unwrap();
        assert_eq!((r.total, r.groups[0].asset.id), (1, 2));
        assert_eq!(l.search_cues("\"church", 3, 50).unwrap().total, 0);
        assert_eq!(l.search_cues("%", 3, 50).unwrap().total, 0, "LIKE 的通配符要转义");
        // 每个素材取前 2 句、还有 1 句
        let r = l.search_cues("龙", 2, 50).unwrap();
        assert_eq!((r.groups[0].lines.len(), r.groups[0].more), (2, 1));
        // 换掉同一种语言的那一份：旧的从索引里删掉
        l.set_cues(1, "zh", "whisper", &[c(1.0, "只剩这一句")]).unwrap();
        assert_eq!(l.search_cues("找一条龙", 3, 50).unwrap().total, 0);
        assert_eq!(l.search_cues("只剩这一句", 3, 50).unwrap().total, 1);
        // 另一种语言是另一份；译文排后面
        l.set_cues(1, "en", "translated", &[c(1.0, "only this line left")]).unwrap();
        assert_eq!(l.cue_langs(1).unwrap().iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["zh", "en"]);
        // 原文和译文同一时刻都搜到：只算一句（原文那句）
        l.set_cues(2, "zh", "translated", &[c(55.0, "老教堂现在是我们的 lab")]).unwrap();
        let r = l.search_cues("lab", 3, 50).unwrap();
        assert_eq!((r.total, r.groups[0].lines[0].text.as_str()), (1, "the old church is our lab now"));
        // 只搜某一类
        assert_eq!(l.search_cues_in("robots", Some("audio"), 3, 50).unwrap().total, 0);
        assert_eq!(l.search_cues_in("robots", Some("video"), 3, 50).unwrap().total, 1);
        // 删素材：逐句字幕和索引一起没了（外键连带删、触发器删索引）
        l.remove(2).unwrap();
        assert_eq!(l.search_cues("robots", 3, 50).unwrap().total, 0);
        assert_eq!(l.cues(2, None).unwrap().1.len(), 0);
        // 有文字稿、没有逐句的：回填的候选
        l.set_transcript(3, "原声没有逐句").unwrap();
        assert_eq!(l.without_cues(10).unwrap().iter().map(|a| a.id).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn filters() {
        let l = lib();
        assert_eq!(l.query(&Query::default()).unwrap().1, 3);
        assert_eq!(l.query(&Query { kind: Some("audio".into()), ..Default::default() }).unwrap().1, 1);
        assert_eq!(l.query(&Query { site: Some("youtube".into()), ..Default::default() }).unwrap().1, 2);
        assert_eq!(l.query(&Query { tags: vec!["科幻".into()], ..Default::default() }).unwrap().0[0].title, "Tears of Steel");
        assert_eq!(l.query(&Query { q: Some("sintel".into()), ..Default::default() }).unwrap().1, 2);
        // 中文两个字走 LIKE，也能搜标签
        assert_eq!(l.query(&Query { q: Some("奇幻".into()), ..Default::default() }).unwrap().1, 1);
    }

    /// 两个字的中文词：字幕里说过它的素材，网格那一路也搜得到（原来只有 3 个字以上的全文检索查得到字幕）
    #[test]
    fn short_words_also_search_subtitles() {
        use crate::subtitle::Cue;
        let l = lib();
        let q = |text: &str| l.query(&Query { q: Some(text.into()), ..Default::default() }).unwrap();
        assert_eq!(q("蝴蝶").1, 0);
        // 逐句字幕里说到了
        l.set_cues(2, "zh", "platform", &[Cue { start: 131.0, end: 134.0, text: "一只蝴蝶停在它的鼻子上".into() }]).unwrap();
        let (items, total) = q("蝴蝶");
        assert_eq!((total, items[0].id), (1, 2));
        // 只有文字稿、没有逐句的旧素材也算
        l.set_transcript(3, "原声里有人说了一句：蝴蝶飞走了").unwrap();
        assert_eq!(q("蝴蝶").1, 2);
        // 一个字也行；和类型筛选一起用
        assert_eq!(q("蝶").1, 2);
        assert_eq!(l.query(&Query { q: Some("蝴蝶".into()), kind: Some("audio".into()), ..Default::default() }).unwrap().1, 1);
        // 标题、标签照旧
        assert_eq!(q("奇幻").1, 1);
        // 字幕删了（素材换了字幕）就搜不到了
        l.set_cues(2, "zh", "platform", &[Cue { start: 1.0, end: 2.0, text: "换了一份".into() }]).unwrap();
        assert_eq!(q("蝴蝶").1, 1);
    }

    /// 量一下：几万句字幕时，两个字的词在网格那一路要多久（LIKE 要扫整张逐句字幕表）。平时不跑：
    /// `cargo test -p captae-core --release --lib short_query_timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn short_query_timing() {
        use crate::subtitle::Cue;
        let dir = tempfile::tempdir().unwrap();
        let l = Library::open(&dir.path().join("lib.db")).unwrap();
        let words = ["今天", "我们", "来看", "这个", "视频", "下载", "的时候", "要注意", "画面", "声音", "字幕", "然后", "所以", "大家", "可以", "试试", "非常", "简单", "一下", "就好"];
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for (assets, per) in [(100usize, 300usize), (300, 300)] {
            let have: i64 = l.with_db(|db| Ok(db.query_row("SELECT count(*) FROM assets", [], |r| r.get(0))?)).unwrap();
            for i in have as usize..assets {
                let id = l.add(&NewAsset { kind: "video".into(), title: format!("第 {i} 条"), path: format!("/m/{i}.mp4").into(), ..Default::default() }).unwrap();
                let cues: Vec<Cue> = (0..per).map(|k| Cue { start: k as f64 * 4.0, end: k as f64 * 4.0 + 3.0, text: (0..8).map(|_| words[(next() % 20) as usize]).collect::<String>() }).collect();
                l.set_cues(id, "zh", "platform", &cues).unwrap();
                l.set_transcript(id, &cues.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ")).unwrap();
            }
            // 一句里有「蝴蝶」的只有一条素材
            l.set_cues(1, "zh", "platform", &[Cue { start: 1.0, end: 2.0, text: "一只蝴蝶".into() }]).unwrap();
            let n: i64 = l.with_db(|db| Ok(db.query_row("SELECT count(*) FROM cues", [], |r| r.get(0))?)).unwrap();
            for (label, text) in [("搜得到的（蝴蝶）", "蝴蝶"), ("搜不到的（企鹅）", "企鹅"), ("很常见的（视频）", "视频")] {
                let mut ms = vec![];
                let mut total = 0;
                for _ in 0..7 {
                    let t = std::time::Instant::now();
                    total = l.query(&Query { q: Some(text.into()), limit: Some(60), ..Default::default() }).unwrap().1;
                    ms.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                ms.sort_by(|a, b| a.total_cmp(b));
                let mut ms2 = vec![];
                for _ in 0..7 {
                    let t = std::time::Instant::now();
                    let _ = l.search_cues_in(text, None, 3, 50).unwrap();
                    ms2.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                ms2.sort_by(|a, b| a.total_cmp(b));
                eprintln!("{assets} 条素材、{n} 句字幕：网格 {label} {total} 条，中位 {:.1} 毫秒；搜台词那一路 中位 {:.1} 毫秒", ms[3], ms2[3]);
            }
        }
    }
    #[test]
    fn tags_and_fts() {
        let l = lib();
        let (v, _) = l.query(&Query { q: Some("Tears".into()), ..Default::default() }).unwrap();
        let id = v[0].id;
        l.add_tags(id, &["参考片段".into()]).unwrap();
        assert_eq!(l.query(&Query { q: Some("参考片段".into()), ..Default::default() }).unwrap().1, 1);
        l.set_transcript(id, "we need to rebuild the robot arm").unwrap();
        assert_eq!(l.query(&Query { q: Some("robot arm".into()), ..Default::default() }).unwrap().0[0].id, id);
        l.remove_tag(id, "参考片段").unwrap();
        assert_eq!(l.query(&Query { q: Some("参考片段".into()), ..Default::default() }).unwrap().1, 0);
        let a = l.get(id).unwrap().unwrap();
        assert_eq!((a.res.as_str(), a.dur.as_str(), a.size.as_str()), ("1920×818", "14:48", "612 MB"));
    }
    #[test]
    fn tag_counts_and_paging() {
        let l = lib();
        let t = l.tags().unwrap();
        assert_eq!(t.len(), 4);
        assert!(t.iter().all(|(_, n)| *n == 1));
        let id = l.by_path(Path::new("/m/tos.mp4")).unwrap().unwrap().id;
        l.add_tags(id, &["短片".into()]).unwrap();
        assert_eq!(l.tags().unwrap()[0], ("短片".to_string(), 2));
        // 分页：总数不受 limit / offset 影响，两页拼起来就是全部
        let q = |offset| Query { limit: Some(2), offset: Some(offset), ..Default::default() };
        let (a, total) = l.query(&q(0)).unwrap();
        let (b, total2) = l.query(&q(2)).unwrap();
        assert_eq!((a.len(), b.len(), total, total2), (2, 1, 3, 3));
        assert!(a.iter().all(|x| x.id != b[0].id));
        // 关键词 + 标签 + 分页一起用
        let (v, n) = l.query(&Query { q: Some("sintel".into()), tags: vec!["短片".into()], limit: Some(1), ..Default::default() }).unwrap();
        assert_eq!((v.len(), n), (1, 1));
    }
    #[test]
    fn query_only_missing_files() {
        let l = lib();
        // lib() 里的三条都是假路径，都算不在了；给其中一条换成真有的文件
        let here = std::env::temp_dir().join(format!("captae-missing-{}.mp4", std::process::id()));
        std::fs::write(&here, b"x").unwrap();
        let id = l.by_path(Path::new("/m/tos.mp4")).unwrap().unwrap().id;
        l.set_path(id, &here).unwrap();
        let gone = |limit, offset| l.query(&Query { missing: true, limit: Some(limit), offset: Some(offset), ..Default::default() }).unwrap();
        let (v, n) = gone(60, 0);
        assert_eq!((v.len(), n), (2, 2));
        assert!(v.iter().all(|a| !a.exists && a.id != id));
        // 分页：总数不受影响，两页拼起来就是全部，顺序和不分页时一样
        let ((a, n1), (b, n2)) = (gone(1, 0), gone(1, 1));
        assert_eq!((a[0].id, b[0].id, n1, n2), (v[0].id, v[1].id, 2, 2));
        assert!(gone(60, 2).0.is_empty());
        // 和别的条件一起用
        assert_eq!(l.query(&Query { missing: true, kind: Some("audio".into()), ..Default::default() }).unwrap().1, 1);
        // 不加这个条件时照旧全都在
        assert_eq!(l.query(&Query::default()).unwrap().1, 3);
        assert_eq!(gone(1, 0).1, 2);
        std::fs::remove_file(&here).unwrap();
        // 往后翻用的是第一页查出来的那一份（不再看盘）；从头查、换了条件都现查
        assert_eq!(gone(1, 1).1, 2);
        assert_eq!(l.query(&Query { missing: true, kind: Some("video".into()), offset: Some(1), ..Default::default() }).unwrap().1, 2);
        assert_eq!(gone(60, 0).1, 3, "文件没了马上就算");
        assert_eq!(gone(1, 2).0.len(), 1);
        // 翻页中途有一条从素材库里去掉了：跳过它，不给空页
        let v = gone(60, 0).0;
        l.remove(v[1].id).unwrap();
        assert_eq!(gone(1, 1).0[0].id, v[2].id);
        // 查完以后去掉了一条、新下的正好拿到它的编号：不把新的当成不在了的
        let l = lib();
        let last = l.query(&Query::default()).unwrap().0.iter().map(|a| a.id).max().unwrap();
        // 让它排在最后（新的在前），翻页才翻得到它
        l.db.lock().unwrap().execute("UPDATE assets SET created_at = 1 WHERE id = ?1", [last]).unwrap();
        let gone = |offset| l.query(&Query { missing: true, limit: Some(2), offset: Some(offset), ..Default::default() }).unwrap().0;
        gone(0);
        assert_eq!(gone(2).iter().map(|a| a.id).collect::<Vec<_>>(), [last]);
        l.remove(last).unwrap();
        assert_eq!(l.add(&NewAsset { kind: "video".into(), title: "新的".into(), path: "/m/new.mp4".into(), ..Default::default() }).unwrap(), last, "编号重用了");
        assert!(gone(2).is_empty());
    }
    #[test]
    fn cache_and_remove() {
        let l = lib();
        let id = l.by_path(Path::new("/m/tos.mp4")).unwrap().unwrap().id;
        assert!(l.cache_get(id, "subs").unwrap().is_none());
        l.cache_set(id, "subs", "[1]").unwrap();
        l.cache_set(id, "subs", "[2]").unwrap();
        assert_eq!(l.cache_get(id, "subs").unwrap().unwrap().0, "[2]");
        l.remove(id).unwrap();
        assert!(l.get(id).unwrap().is_none());
        assert!(l.cache_get(id, "subs").unwrap().is_none());
        assert_eq!(l.query(&Query { q: Some("Tears".into()), ..Default::default() }).unwrap().1, 0);
        assert_eq!(l.tags().unwrap().iter().find(|(t, _)| t == "科幻"), None);
    }
    #[test]
    fn readd_keeps_id() {
        let l = lib();
        let id = l.by_path(Path::new("/m/tos.mp4")).unwrap().unwrap().id;
        let id2 = l.add(&NewAsset { kind: "video".into(), title: "ToS again".into(), path: "/m/tos.mp4".into(), ..Default::default() }).unwrap();
        assert_eq!(id, id2);
        assert_eq!(l.get(id).unwrap().unwrap().tags, vec!["科幻"]);
    }

    /// 最后一轮第 2 项：录直播录下来的不算「下载过了」（直播频道的链接每次录的是不同的内容），普通视频照旧
    #[test]
    fn clips_are_not_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let l = Library::open(&dir.path().join("lib.db")).unwrap();
        let f = |n: &str| {
            let p = dir.path().join(n);
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let u = "https://www.youtube.com/watch?v=abc";
        // 只下了一段：不算这个链接下载过了
        let c = l.add(&NewAsset { kind: "video".into(), title: "视频 1:23–4:56".into(), source_url: u.into(), page_url: u.into(), path: f("c.mp4"), clip: true, ..Default::default() }).unwrap();
        assert!(l.get(c).unwrap().unwrap().clip);
        assert!(l.find_by_url(u, true).unwrap().is_none());
        // 后来整个下载了：找到的是整个的那一条，不是更新的片段
        let full = l.add(&NewAsset { kind: "video".into(), title: "视频".into(), source_url: u.into(), page_url: u.into(), path: f("full.mp4"), ..Default::default() }).unwrap();
        l.add(&NewAsset { kind: "video".into(), title: "视频 0:10–0:20".into(), source_url: u.into(), page_url: u.into(), path: f("c2.mp4"), clip: true, ..Default::default() }).unwrap();
        assert_eq!(l.find_by_url(u, true).unwrap().unwrap().id, full);
    }

    #[test]
    fn live_recordings_are_not_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let f = |n: &str| {
            let p = dir.path().join(n);
            std::fs::write(&p, b"x").unwrap();
            p
        };
        let l = Library::memory().unwrap();
        // 同一个直播频道录过一次（整页交给 yt-dlp 的：来源链接和来源页面都是频道地址）
        let ch = "https://live.example.com/channel/1";
        let rec = l.add(&NewAsset { kind: "video".into(), title: "直播 2026-11-24 08_00".into(), source_url: ch.into(), page_url: ch.into(), path: f("rec.mp4"), live: true, ..Default::default() }).unwrap();
        assert!(l.get(rec).unwrap().unwrap().live);
        assert!(l.find_by_url(ch, false).unwrap().is_none() && l.find_by_url(ch, true).unwrap().is_none(), "录过的直播链接不算下载过了");
        // 直播录像转换出来的（带着同一个来源链接）也不算
        l.add(&NewAsset { kind: "audio".into(), title: "直播 mp3".into(), source_url: ch.into(), path: f("rec.mp3"), parent_id: Some(rec), live: true, ..Default::default() }).unwrap();
        assert!(l.find_by_url(ch, true).unwrap().is_none());
        // 本机直播 HLS 录的：插件按 M3U8 地址查
        let m3u8 = "http://127.0.0.1:18791/hls/live.m3u8";
        l.add(&NewAsset { kind: "video".into(), title: "live".into(), source_url: m3u8.into(), page_url: "http://127.0.0.1:18791/live.html".into(), path: f("live.mp4"), live: true, ..Default::default() }).unwrap();
        assert!(l.find_by_url(m3u8, false).unwrap().is_none() && l.find_by_url("http://127.0.0.1:18791/live.html", true).unwrap().is_none());
        // 普通视频照旧
        let vod = "https://video.example.com/watch/7";
        let id = l.add(&NewAsset { kind: "video".into(), title: "点播".into(), source_url: vod.into(), page_url: vod.into(), path: f("vod.mp4"), ..Default::default() }).unwrap();
        assert_eq!(l.find_by_url(vod, true).unwrap().map(|a| a.id), Some(id));
        assert!(!l.get(id).unwrap().unwrap().live);
        // 同一个链接既录过直播、又下过普通视频（直播结束后的回放）：按下过回放算
        let vod2 = l.add(&NewAsset { kind: "video".into(), title: "回放".into(), source_url: ch.into(), page_url: ch.into(), path: f("replay.mp4"), ..Default::default() }).unwrap();
        assert_eq!(l.find_by_url(ch, true).unwrap().map(|a| a.id), Some(vod2));
        // 同一个文件重新入库时跟着改（录像被当成普通下载重新入库就不再是直播）
        l.add(&NewAsset { kind: "video".into(), title: "live".into(), source_url: m3u8.into(), path: dir.path().join("live.mp4"), ..Default::default() }).unwrap();
        assert!(l.find_by_url(m3u8, false).unwrap().is_some());
    }

    /// 分类：建、改名、合并、删；素材放进去、按分类查；用户亲手放的记着；分类名和 AI 描述能搜到
    #[test]
    fn categories_basic() {
        let l = lib();
        let all = l.query(&Query::default()).unwrap().0;
        let (a, b, c) = (all[0].id, all[1].id, all[2].id);
        let film = l.add_category("影视", "电影和短片", "ai").unwrap();
        let music = l.add_category("音乐", "", "ai").unwrap();
        assert_eq!(l.add_category(" 影视 ", "", "user").unwrap(), film, "同名的用原来的");
        l.set_category(&[a, b], Some(film), "ai").unwrap();
        l.set_category(&[c], Some(music), "user").unwrap();
        let (cats, none) = l.categories().unwrap();
        assert_eq!((cats.len(), cats[0].count, cats[1].count, none), (2, 2, 1, 0));
        assert_eq!(l.query(&Query { cat: Some(film), ..Default::default() }).unwrap().1, 2);
        assert_eq!(l.query(&Query { category: Some("音乐".into()), ..Default::default() }).unwrap().1, 1);
        assert_eq!(l.get(c).unwrap().unwrap().category_by, "user");
        // 分类名进了全文检索；改名以后跟着变
        assert_eq!(l.query(&Query { q: Some("影视".into()), ..Default::default() }).unwrap().1, 2);
        l.update_category(film, Some("电影短片"), None, Some("user")).unwrap();
        assert_eq!(l.query(&Query { q: Some("电影短片".into()), ..Default::default() }).unwrap().1, 2);
        assert!(l.update_category(film, Some("音乐"), None, None).is_err(), "不能和别的分类重名");
        // 用户亲手放的不在「要整理的」里
        assert_eq!(l.pick(&Pick::NotByUser).unwrap().len(), 2);
        // 合并：素材挪过去
        l.merge_category(music, film).unwrap();
        let (cats, _) = l.categories().unwrap();
        assert_eq!((cats.len(), cats[0].count), (1, 3));
        // 删分类：素材回到未分类，谁放的照旧
        l.delete_category(film).unwrap();
        let (cats, none) = l.categories().unwrap();
        assert_eq!((cats.len(), none), (0, 3));
        assert_eq!(l.query(&Query { cat: Some(0), ..Default::default() }).unwrap().1, 3);
        assert_eq!(l.get(c).unwrap().unwrap().category_by, "user");
        assert_eq!(l.pick(&Pick::Uncategorized).unwrap().len(), 2);
        // AI 看封面写的描述也能搜到
        l.cache_set_indexed(a, "ai_caption", "日程管理软件的界面演示").unwrap();
        assert_eq!(l.query(&Query { q: Some("日程管理".into()), ..Default::default() }).unwrap().0[0].id, a);
    }

    /// 分类的编号不重复用；放进、并进已经不在的分类报错，不留下挂空的素材；
    /// AI 归类的结果不盖用户亲手放的；`write` 里中途出错全部退回
    #[test]
    fn categories_stay_consistent() {
        let l = lib();
        let all = l.query(&Query::default()).unwrap().0;
        let (a, b) = (all[0].id, all[1].id);
        let x = l.add_category("甲", "", "ai").unwrap();
        let y = l.add_category("乙", "", "ai").unwrap();
        l.delete_category(y).unwrap();
        let z = l.add_category("丙", "", "ai").unwrap();
        assert!(z > y, "删掉最大编号的分类以后，新建的不用它的编号");
        assert!(l.set_category(&[a], Some(y), "user").is_err());
        assert!(l.merge_category(x, y).is_err());
        assert_eq!(l.get(a).unwrap().unwrap().category_id, None);
        assert_eq!(l.categories().unwrap().0.iter().find(|c| c.id == x).unwrap().count, 0);
        // file_ai：用户亲手放的不动、分类不在的不动，其余写分类和 AI 标签
        l.set_category(&[b], Some(z), "user").unwrap();
        let tags = vec!["标签".to_string()];
        assert!(!l.write(|t| t.file_ai(b, Some(x), &tags)).unwrap());
        assert!(!l.write(|t| t.file_ai(a, Some(y), &tags)).unwrap());
        assert!(l.write(|t| t.file_ai(a, Some(x), &tags)).unwrap());
        let got = l.get(a).unwrap().unwrap();
        assert_eq!((got.category_id, got.category_by.as_str(), got.ai_tags), (Some(x), "ai", tags));
        assert_eq!(l.get(b).unwrap().unwrap().category_id, Some(z));
        // 中途出错：前面做的也退回
        let r: Result<()> = l.write(|t| {
            t.add_category("丁", "", "ai")?;
            t.delete_category(x)?;
            anyhow::bail!("中途出错")
        });
        assert!(r.is_err());
        let names: Vec<String> = l.categories().unwrap().0.into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["甲", "丙"]);
        assert_eq!(l.get(a).unwrap().unwrap().category_id, Some(x));
    }

    /// AI 加的标签单独记着：换、清都只动 AI 的；用户再加一次同名的就算用户的
    #[test]
    fn ai_tags_are_separate() {
        let l = lib();
        let id = l.by_path(Path::new("/m/tos.mp4")).unwrap().unwrap().id;
        l.set_ai_tags(id, &["机器人".into(), "科幻".into(), "阿姆斯特丹".into()]).unwrap();
        let a = l.get(id).unwrap().unwrap();
        assert_eq!(a.tags, vec!["科幻", "机器人", "阿姆斯特丹"], "和用户同名的不重复加");
        assert_eq!(a.ai_tags, vec!["机器人", "阿姆斯特丹"]);
        l.add_tags(id, &["机器人".into()]).unwrap();
        assert_eq!(l.get(id).unwrap().unwrap().ai_tags, vec!["阿姆斯特丹"]);
        assert_eq!(l.query(&Query { q: Some("阿姆斯特丹".into()), ..Default::default() }).unwrap().1, 1);
        assert_eq!(l.clear_ai_tags().unwrap(), 1);
        assert_eq!(l.get(id).unwrap().unwrap().tags, vec!["科幻", "机器人"]);
    }

    /// 9 月的第一版建的素材库没有 live 列：打开时补上，原来的素材都不是直播、照常查得到；
    /// 补过列以后，旧版的写法（INSERT 写明列名、SELECT * 按列名取）照样能读写——退回旧版不会坏
    #[test]
    fn old_library_gets_live_column() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("captae.db");
        let file = dir.path().join("v.mp4");
        std::fs::write(&file, b"x").unwrap();
        {
            let c = Connection::open(&db).unwrap();
            c.execute_batch(SCHEMA).unwrap();
            assert!(!c.prepare("SELECT 1 FROM pragma_table_info('assets') WHERE name = 'live'").unwrap().exists([]).unwrap(), "第一版的表里没有 live");
            c.execute(
                "INSERT INTO assets(kind,title,description,source_url,page_url,site,uploader,path,format,width,height,duration,size,thumb,parent_id,created_at)
                 VALUES ('video','旧的','','https://a.com/v.mp4','https://a.com/watch/1','a.com','',?1,'MP4',640,360,10.0,1,NULL,NULL,1)",
                [file.display().to_string()],
            )
            .unwrap();
            c.execute("INSERT INTO tags(asset_id, tag) VALUES (1, '旧标签')", []).unwrap();
        }
        let l = Library::open(&db).unwrap();
        let a = l.find_by_url("https://a.com/watch/1", true).unwrap().unwrap();
        assert_eq!((a.title.as_str(), a.live, a.tags.clone()), ("旧的", false, vec!["旧标签".to_string()]));
        // 分类的列也加上了：旧素材是「还没整理过」，旧标签算用户的
        assert_eq!((a.category_id, a.category_by.as_str(), a.ai_tags.len()), (None, "", 0));
        assert!(!a.clip, "旧素材不是只下了一段的");
        l.add(&NewAsset { kind: "video".into(), title: "新录的".into(), source_url: "https://a.com/live".into(), path: dir.path().join("r.mp4"), live: true, ..Default::default() }).unwrap();
        drop(l);
        // 再打开一次：列已经有了，不再补
        let l = Library::open(&db).unwrap();
        assert_eq!(l.count().unwrap(), 2);
        drop(l);
        // 旧版的写法照样能用
        let c = Connection::open(&db).unwrap();
        c.execute(
            "INSERT INTO assets(kind,title,description,source_url,page_url,site,uploader,path,format,width,height,duration,size,thumb,parent_id,created_at)
             VALUES ('audio','旧版又下了一个','','https://b.com/a.mp3','','b.com','','/m/a.mp3','MP3',NULL,NULL,3.0,1,NULL,NULL,2)",
            [],
        )
        .unwrap();
        let titles: Vec<String> = c.prepare("SELECT * FROM assets ORDER BY id").unwrap().query_map([], |r| r.get("title")).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(titles, ["旧的", "新录的", "旧版又下了一个"]);
        let live: i64 = c.query_row("SELECT live FROM assets WHERE title = '旧版又下了一个'", [], |r| r.get(0)).unwrap();
        assert_eq!(live, 0, "旧版写进来的默认不是直播");
    }
}

// ------------------------------------------------------------------ 服务器程序的表（crates/captae-server，1.0 第 3 阶段）
//
// 自己部署的网页版把登录相关的状态（通行密钥、恢复码、会话、设备令牌、限速、访问密码的哈希）和交上来的 cookies
// 都存进素材库这一个 SQLite 文件：以后按用量计费的平台上只要复制这一个库，全部状态就跟着走（docs/DESIGN.md 第 17 节）。
// 表名一律以 `server_` 开头。桌面端、手机端不建这些表：只有服务器程序第一次调 [`Library::server_db`] 时才建。

const SERVER_SCHEMA: &str = r#"
-- 零散的几样：认领码、主人的编号、访问密码的哈希、上次查新版的结果……
CREATE TABLE IF NOT EXISTS server_kv (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- 通行密钥：data 是 webauthn-rs 的 Passkey（JSON，里面只有公钥）；rp_id 是注册时的域名，只在同一个域名下能用
CREATE TABLE IF NOT EXISTS server_passkeys (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL DEFAULT '',
  rp_id      TEXT NOT NULL,
  data       TEXT NOT NULL,
  added_at   INTEGER NOT NULL,
  last_used  INTEGER
);
-- 恢复码：只存哈希（argon2id，每个自己的盐），用过记下时间
CREATE TABLE IF NOT EXISTS server_recovery (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  hash       TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  used_at    INTEGER
);
-- 会话：只存令牌的 SHA-256。via：passkey / recovery / password；passkey_id：这次登录用的是哪一把
CREATE TABLE IF NOT EXISTS server_sessions (
  hash       TEXT PRIMARY KEY,
  via        TEXT NOT NULL,
  passkey_id TEXT,
  agent      TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_seen  INTEGER NOT NULL
);
-- 设备令牌（浏览器插件，以后还有手机）：只存令牌的 SHA-256。scope 决定它能调什么
CREATE TABLE IF NOT EXISTS server_devices (
  id         TEXT PRIMARY KEY,
  hash       TEXT NOT NULL UNIQUE,
  scope      TEXT NOT NULL,
  name       TEXT NOT NULL DEFAULT '',
  browser    TEXT NOT NULL DEFAULT '',
  os         TEXT NOT NULL DEFAULT '',
  version    TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  last_seen  INTEGER
);
-- 限速：每个桶（入口 + 来源地址，或者全局）在这段时间里失败了几次、锁到什么时候
CREATE TABLE IF NOT EXISTS server_limits (
  bucket       TEXT PRIMARY KEY,
  fails        INTEGER NOT NULL DEFAULT 0,
  first_at     INTEGER NOT NULL DEFAULT 0,
  locked_until INTEGER NOT NULL DEFAULT 0,
  locks        INTEGER NOT NULL DEFAULT 0
);
-- 交到服务器上的登录状态（cookies）：上传的 cookies.txt 或者浏览器插件交的。值只在下载时读出来给下载工具
CREATE TABLE IF NOT EXISTS server_cookies (
  domain    TEXT NOT NULL,
  path      TEXT NOT NULL DEFAULT '/',
  name      TEXT NOT NULL,
  value     TEXT NOT NULL,
  secure    INTEGER NOT NULL DEFAULT 0,
  http_only INTEGER NOT NULL DEFAULT 0,
  host_only INTEGER NOT NULL DEFAULT 0,
  expires   INTEGER,
  site      TEXT NOT NULL,              -- 归到哪个网站：youtube / bilibili / host:example.com（login::site_key）
  via       TEXT NOT NULL,              -- file / extension
  source    TEXT NOT NULL DEFAULT '',   -- 插件交的：哪个浏览器
  at        INTEGER NOT NULL,
  PRIMARY KEY (domain, path, name)
);
CREATE INDEX IF NOT EXISTS server_cookies_site ON server_cookies(site);
"#;

/// 服务器程序用同一个版本的 rusqlite（`captae_core::library::rusqlite`），不另外依赖一份
pub use rusqlite;

impl Library {
    /// 服务器程序拿着素材库的连接读写自己的 `server_` 表。第一次调时把表建好（`CREATE … IF NOT EXISTS`）
    pub fn server_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let db = self.db.lock().unwrap();
        // 看一眼建过没有（查 sqlite_master 的一行，很便宜）；没建过就建
        let fresh = !db.prepare_cached("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'server_cookies'")?.exists([])?;
        if fresh {
            db.execute_batch(SERVER_SCHEMA)?;
        }
        f(&db)
    }

    /// 放在这个文件夹里（子文件夹也算）的素材：编号和路径，先入库的在前
    pub fn files_under(&self, dir: &Path) -> Result<Vec<(i64, PathBuf)>> {
        let db = self.db.lock().unwrap();
        let rows: Vec<(i64, String)> = db.prepare("SELECT id, path FROM assets ORDER BY id")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|x| x.ok()).collect();
        Ok(rows.into_iter().map(|(id, p)| (id, PathBuf::from(p))).filter(|(_, p)| p.starts_with(dir)).collect())
    }

    /// 路径在这个文件夹下面的素材（图集下完以后一条条传到对象存储用，storage/）
    pub fn ids_under(&self, dir: &Path) -> Result<Vec<i64>> {
        let db = self.db.lock().unwrap();
        let rows: Vec<(i64, String)> = db.prepare("SELECT id, path FROM assets ORDER BY id")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.filter_map(|x| x.ok()).collect();
        Ok(rows.into_iter().filter(|(_, p)| Path::new(p).starts_with(dir)).map(|(id, _)| id).collect())
    }
}
