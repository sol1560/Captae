//! 画面向量在素材库（SQLite）里怎么存、怎么读。表建在素材库同一个文件里，素材删了外键连带删。
//!
//! - `frame_vecs`：一帧一行，向量是 772 字节（[`super::quant`]）。
//! - `frame_assets`：每条素材看过没有、用哪个型号、哪种精度看的（[`super::model_tag`]）。型号、精度、量化办法换了，记的名字就对不上，这条素材会重新看。
//! - `vision_meta`：开关、暂停，和一个只增不减的版本号 `gen`（`frame_vecs` 每插一行、每删一行加一，触发器做的；
//!   删素材时外键连带删掉的也算）。查询时把向量全读进内存，版本号没变就不重读。

use super::quant;
use crate::library::Library;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::PathBuf;

/// 建表。写成 `IF NOT EXISTS`：旧的素材库打开时补上；旧版 Captae 不认识这几张表也照样能读写（删素材时触发器照样跑）
pub(crate) const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS frame_vecs (
  id       INTEGER PRIMARY KEY AUTOINCREMENT,
  asset_id INTEGER NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
  at_ms    INTEGER NOT NULL,           -- 这一帧在第几毫秒；图片素材是 0
  kind     TEXT NOT NULL DEFAULT '',   -- shot 每个镜头的那一帧 / extra 长镜头里每 30 秒补的 / image 图片素材
  vec      BLOB NOT NULL               -- 4 字节缩放系数 + 768 个 int8
);
CREATE INDEX IF NOT EXISTS frame_vecs_asset ON frame_vecs(asset_id, at_ms);
CREATE TABLE IF NOT EXISTS frame_assets (
  asset_id INTEGER PRIMARY KEY REFERENCES assets(id) ON DELETE CASCADE,
  model    TEXT NOT NULL,              -- 用哪个型号、精度、量化办法算的
  state    TEXT NOT NULL,              -- done 看完了 / failed 没看成（读不了）/ later 这次没看成、过一阵再试（文件这时不在、取不回来、模型起不来）
  frames   INTEGER NOT NULL DEFAULT 0,
  note     TEXT NOT NULL DEFAULT '',   -- 没看成的原因
  at       INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS vision_meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
INSERT OR IGNORE INTO vision_meta(key, value) VALUES ('gen', '0');
CREATE TRIGGER IF NOT EXISTS frame_vecs_ai AFTER INSERT ON frame_vecs BEGIN
  UPDATE vision_meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'gen';
END;
CREATE TRIGGER IF NOT EXISTS frame_vecs_ad AFTER DELETE ON frame_vecs BEGIN
  UPDATE vision_meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'gen';
END;
"#;

/// 要看画面的素材：视频和图片
const ELIGIBLE: &str = "a.kind IN ('video', 'image')";

/// 排着队的一条素材
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub id: i64,
    pub kind: String,
    pub path: PathBuf,
    pub duration: Option<f64>,
}

/// 抽出来的一帧，等着存
#[derive(Debug, Clone)]
pub struct NewFrame {
    pub at_ms: i64,
    pub kind: &'static str,
    /// 归一化的 768 维向量
    pub vec: Vec<f32>,
}

/// 读进内存的全部向量。`data` 是一帧接一帧连着放的 int8（每帧 768 个）
#[derive(Debug, Default)]
pub struct Loaded {
    pub gen: i64,
    pub model: String,
    pub asset: Vec<i64>,
    pub at_ms: Vec<i64>,
    pub scale: Vec<f32>,
    pub data: Vec<i8>,
}

impl Loaded {
    pub fn len(&self) -> usize {
        self.asset.len()
    }
    pub fn is_empty(&self) -> bool {
        self.asset.is_empty()
    }
}

fn meta(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT value FROM vision_meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

/// 读一项（开关、暂停）
pub fn meta_get(lib: &Library, key: &str) -> Result<Option<String>> {
    lib.with_db(|db| meta(db, key))
}

/// 写一项
pub fn meta_set(lib: &Library, key: &str, value: &str) -> Result<()> {
    lib.with_db(|db| {
        db.execute("INSERT INTO vision_meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", params![key, value])?;
        Ok(())
    })
}

/// 向量表现在的版本号
pub fn gen(lib: &Library) -> Result<i64> {
    lib.with_db(|db| Ok(db.query_row("SELECT CAST(value AS INTEGER) FROM vision_meta WHERE key = 'gen'", [], |r| r.get(0)).optional()?.unwrap_or(0)))
}

/// 记成「过一阵再试」的素材隔多久再排一次
pub const RETRY_LATER_MS: i64 = 60 * 60 * 1000;

/// 还没用这个型号看过的素材，新入库的在前，最多 `limit` 条。记成「过一阵再试」（[`later`]）的过了 [`RETRY_LATER_MS`] 也算，排在从没看过的后面
pub fn pending(lib: &Library, model: &str, limit: usize) -> Result<Vec<Pending>> {
    lib.with_db(|db| {
        let mut st = db.prepare_cached(&format!(
            "SELECT a.id, a.kind, a.path, a.duration FROM assets a
             LEFT JOIN frame_assets f ON f.asset_id = a.id AND f.model = ?1
             WHERE {ELIGIBLE} AND (f.asset_id IS NULL OR (f.state = 'later' AND f.at <= ?3))
             ORDER BY (f.asset_id IS NOT NULL), a.created_at DESC, a.id DESC LIMIT ?2"
        ))?;
        let v = st
            .query_map(params![model, limit as i64, crate::util::now_ms() - RETRY_LATER_MS], |r| Ok(Pending { id: r.get(0)?, kind: r.get(1)?, path: PathBuf::from(r.get::<_, String>(2)?), duration: r.get(3)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(v)
    })
}

/// 回（用这个型号看过的素材数，要看的素材一共多少，记下的帧数）。没看成的也算看过（不然进度永远到不了头）
pub fn counts(lib: &Library, model: &str) -> Result<(u64, u64, u64)> {
    lib.with_db(|db| {
        let total: i64 = db.query_row(&format!("SELECT count(*) FROM assets a WHERE {ELIGIBLE}"), [], |r| r.get(0))?;
        let seen: i64 = db.query_row(&format!("SELECT count(*) FROM assets a JOIN frame_assets f ON f.asset_id = a.id AND f.model = ?1 WHERE {ELIGIBLE}"), [model], |r| r.get(0))?;
        let frames: i64 = db.query_row("SELECT COALESCE(sum(frames), 0) FROM frame_assets WHERE model = ?1 AND state = 'done'", [model], |r| r.get(0))?;
        Ok((seen as u64, total as u64, frames as u64))
    })
}

/// 一条素材看完了：换掉它原来的帧，记下是用哪个型号看的。一个事务里做完，中途退出不会留下半条。
/// 素材在这期间被删了（外键对不上）就什么都不写，回 false
pub fn save(lib: &Library, asset_id: i64, model: &str, frames: &[NewFrame]) -> Result<bool> {
    lib.with_db(|db| {
        let tx = db.unchecked_transaction()?;
        if !tx.prepare_cached("SELECT 1 FROM assets WHERE id = ?1")?.exists([asset_id])? {
            return Ok(false);
        }
        tx.execute("DELETE FROM frame_vecs WHERE asset_id = ?1", [asset_id])?;
        {
            let mut ins = tx.prepare_cached("INSERT INTO frame_vecs(asset_id, at_ms, kind, vec) VALUES (?1, ?2, ?3, ?4)")?;
            for f in frames {
                ins.execute(params![asset_id, f.at_ms, f.kind, quant::pack(&f.vec)])?;
            }
        }
        tx.execute(
            "INSERT INTO frame_assets(asset_id, model, state, frames, note, at) VALUES (?1, ?2, 'done', ?3, '', ?4)
             ON CONFLICT(asset_id) DO UPDATE SET model = excluded.model, state = 'done', frames = excluded.frames, note = '', at = excluded.at",
            params![asset_id, model, frames.len() as i64, crate::util::now_ms()],
        )?;
        tx.commit()?;
        Ok(true)
    })
}

/// 一条素材没看成（ffmpeg 读不了）：记下来，不再排它；「重新来过」时会再试
pub fn fail(lib: &Library, asset_id: i64, model: &str, note: &str) -> Result<()> {
    mark(lib, asset_id, model, "failed", note)
}

/// 这次没看成，但不是这条素材的毛病（文件这时不在：外接硬盘没插；对象存储一时取不回来、临时盘不够；模型起不来）：
/// 记成「过一阵再试」，过了 [`RETRY_LATER_MS`] 再排（[`pending`]）。进度里它算看过（不然进度到不了头）。
/// 原来这些也记成 failed：硬盘没插时打开一次，几秒里所有没看过的素材全成了「没看成」，插回来也不会再看，只能整个「重新来过」
pub fn later(lib: &Library, asset_id: i64, model: &str, note: &str) -> Result<()> {
    mark(lib, asset_id, model, "later", note)
}

fn mark(lib: &Library, asset_id: i64, model: &str, state: &str, note: &str) -> Result<()> {
    lib.with_db(|db| {
        let tx = db.unchecked_transaction()?;
        if !tx.prepare_cached("SELECT 1 FROM assets WHERE id = ?1")?.exists([asset_id])? {
            return Ok(());
        }
        tx.execute("DELETE FROM frame_vecs WHERE asset_id = ?1", [asset_id])?;
        tx.execute(
            "INSERT INTO frame_assets(asset_id, model, state, frames, note, at) VALUES (?1, ?2, ?3, 0, ?4, ?5)
             ON CONFLICT(asset_id) DO UPDATE SET model = excluded.model, state = excluded.state, frames = 0, note = excluded.note, at = excluded.at",
            params![asset_id, model, state, note.chars().take(300).collect::<String>(), crate::util::now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    })
}

/// 重新来过：清掉记下的全部画面
pub fn clear(lib: &Library) -> Result<()> {
    lib.with_db(|db| {
        db.execute_batch("BEGIN; DELETE FROM frame_vecs; DELETE FROM frame_assets; COMMIT;")?;
        Ok(())
    })
}

/// 把这个型号算的向量全读进内存。别的型号留下的（换了型号、还没轮到重看的素材）不读：两种型号的向量不能放在一起比
pub fn load(lib: &Library, model: &str) -> Result<Loaded> {
    lib.with_db(|db| {
        // 版本号和向量在同一把锁里读，对得上
        let gen: i64 = db.query_row("SELECT CAST(value AS INTEGER) FROM vision_meta WHERE key = 'gen'", [], |r| r.get(0)).optional()?.unwrap_or(0);
        let n: i64 = db.query_row("SELECT COALESCE(sum(frames), 0) FROM frame_assets WHERE model = ?1 AND state = 'done'", [model], |r| r.get(0))?;
        let mut out = Loaded { gen, model: model.to_string(), ..Default::default() };
        out.asset.reserve(n as usize);
        out.at_ms.reserve(n as usize);
        out.scale.reserve(n as usize);
        out.data.reserve(n as usize * super::DIM);
        let mut st = db.prepare_cached(
            "SELECT v.asset_id, v.at_ms, v.vec FROM frame_vecs v JOIN frame_assets f ON f.asset_id = v.asset_id AND f.model = ?1 AND f.state = 'done'
             ORDER BY v.asset_id, v.at_ms",
        )?;
        let mut rows = st.query([model])?;
        while let Some(r) = rows.next()? {
            let blob = r.get_ref(2)?.as_blob()?;
            let Some((scale, q)) = quant::unpack(blob) else { continue };
            out.asset.push(r.get(0)?);
            out.at_ms.push(r.get(1)?);
            out.scale.push(scale);
            out.data.extend_from_slice(q);
        }
        Ok(out)
    })
}

/// 素材库里现在有哪些素材记着帧（清理小图目录时对照）
pub fn assets_with_frames(lib: &Library) -> Result<std::collections::HashSet<i64>> {
    lib.with_db(|db| {
        let mut st = db.prepare("SELECT asset_id FROM frame_assets")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(v)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::NewAsset;
    use crate::vision::quant::tests::Rng;

    pub(crate) fn asset(lib: &Library, name: &str, kind: &str) -> i64 {
        lib.add(&NewAsset { kind: kind.into(), title: name.into(), path: PathBuf::from(format!("/tmp/captae-vision-test/{name}")), duration: Some(60.0), ..Default::default() }).unwrap()
    }

    fn frames(r: &mut Rng, n: usize) -> Vec<NewFrame> {
        (0..n).map(|i| NewFrame { at_ms: i as i64 * 1000, kind: "shot", vec: r.unit() }).collect()
    }

    #[test]
    fn save_load_and_cascade_delete() {
        let lib = Library::memory().unwrap();
        let mut r = Rng(7);
        let (a, b, c) = (asset(&lib, "a.mp4", "video"), asset(&lib, "b.mp4", "video"), asset(&lib, "c.mp3", "audio"));
        // 音频不排
        let p = pending(&lib, "m1", 10).unwrap();
        assert_eq!(p.iter().map(|x| x.id).collect::<std::collections::HashSet<_>>(), [a, b].into());
        assert!(!p.iter().any(|x| x.id == c));
        assert_eq!(counts(&lib, "m1").unwrap(), (0, 2, 0));

        let g0 = gen(&lib).unwrap();
        let fa = frames(&mut r, 3);
        assert!(save(&lib, a, "m1", &fa).unwrap());
        assert!(save(&lib, b, "m1", &frames(&mut r, 2)).unwrap());
        assert!(gen(&lib).unwrap() > g0, "插了行，版本号要变");
        assert_eq!(counts(&lib, "m1").unwrap(), (2, 2, 5));
        assert!(pending(&lib, "m1", 10).unwrap().is_empty());

        let l = load(&lib, "m1").unwrap();
        assert_eq!((l.len(), l.data.len()), (5, 5 * 768));
        // 读回来的和量化的一样
        let (s, q) = quant::quantize(&fa[1].vec);
        let i = l.asset.iter().zip(&l.at_ms).position(|(id, at)| *id == a && *at == 1000).unwrap();
        assert_eq!(l.scale[i], s);
        assert_eq!(&l.data[i * 768..(i + 1) * 768], &q[..]);

        // 同一条素材再存一次是换掉，不是加
        assert!(save(&lib, a, "m1", &frames(&mut r, 1)).unwrap());
        assert_eq!(counts(&lib, "m1").unwrap(), (2, 2, 3));

        // 素材删了，向量跟着删，版本号也变（查询那边据此重读）
        let g1 = gen(&lib).unwrap();
        lib.remove(a).unwrap();
        assert_eq!(counts(&lib, "m1").unwrap(), (1, 1, 2));
        assert_eq!(load(&lib, "m1").unwrap().len(), 2);
        assert!(gen(&lib).unwrap() > g1, "外键连带删掉的也要让版本号变");
        // 已经删掉的素材：存不进去，也不报错
        assert!(!save(&lib, a, "m1", &frames(&mut r, 1)).unwrap());
        fail(&lib, a, "m1", "x").unwrap();
        assert_eq!(counts(&lib, "m1").unwrap(), (1, 1, 2));
    }

    #[test]
    fn another_model_means_look_again() {
        let lib = Library::memory().unwrap();
        let mut r = Rng(9);
        let (a, b) = (asset(&lib, "a.mp4", "video"), asset(&lib, "b.png", "image"));
        save(&lib, a, "old", &frames(&mut r, 2)).unwrap();
        save(&lib, b, "old", &frames(&mut r, 1)).unwrap();
        // 换了型号：都要重新看；旧型号的向量不读进来
        assert_eq!(pending(&lib, "new", 10).unwrap().len(), 2);
        assert_eq!(counts(&lib, "new").unwrap(), (0, 2, 0));
        assert_eq!(load(&lib, "new").unwrap().len(), 0);
        assert_eq!(load(&lib, "old").unwrap().len(), 3);
        // 重看了一条：这条的旧向量被换掉
        save(&lib, a, "new", &frames(&mut r, 4)).unwrap();
        assert_eq!(counts(&lib, "new").unwrap(), (1, 2, 4));
        assert_eq!(load(&lib, "new").unwrap().len(), 4);
        assert_eq!(load(&lib, "old").unwrap().len(), 1);
    }

    #[test]
    fn failed_counts_as_seen_and_clear_starts_over() {
        let lib = Library::memory().unwrap();
        let mut r = Rng(11);
        let (a, b) = (asset(&lib, "a.mp4", "video"), asset(&lib, "b.mp4", "video"));
        save(&lib, a, "m", &frames(&mut r, 2)).unwrap();
        fail(&lib, b, "m", "文件已经不在了").unwrap();
        assert_eq!(counts(&lib, "m").unwrap(), (2, 2, 2));
        assert!(pending(&lib, "m", 10).unwrap().is_empty());
        clear(&lib).unwrap();
        assert_eq!(counts(&lib, "m").unwrap(), (0, 2, 0));
        assert_eq!(pending(&lib, "m", 10).unwrap().len(), 2);
        meta_set(&lib, "paused", "1").unwrap();
        meta_set(&lib, "paused", "0").unwrap();
        assert_eq!(meta_get(&lib, "paused").unwrap().as_deref(), Some("0"));
        assert_eq!(meta_get(&lib, "nope").unwrap(), None);
    }
}
