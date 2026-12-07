//! 数据目录、下载目录换了地方以后，把记着的路径跟着改过来（`MobileCore::new` 在打开核心之前调）。
//!
//! iOS 的数据容器路径里有一段系统分配的编号（`…/Application/<编号>/Library/Application Support/Captae/…`）：
//! 从备份恢复、换机迁移以后这一段会变，而素材库、队列、「存到手机」的记录里记的都是带着旧编号的完整路径——
//! 素材还在列表里，文件其实也跟着搬过来了，但按旧路径一个都找不到（封面全空、放不了、删不掉）。0.5.0 就是这样。
//!
//! 做法：每次打开把这次的两个目录记在 `<数据目录>/roots.json`。下次打开发现和记着的不一样，就把
//! 素材库（`assets.path`、`assets.thumb`）和数据目录里那几个 json（队列、设置以外的记录）里以旧位置开头的路径换成新位置的。
//! 这个办法之前装的没有记录：从素材库里记着的路径推（路径里有「…/Captae/Downloads/…」这一段、换到新位置以后文件确实在，才认）。
//! Android 的数据目录平时不变，照样走一遍，不花什么。

use captae_core::library::rusqlite::{self, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Roots {
    data: String,
    downloads: String,
}

/// 出了错只记日志：这一步做不成不该让 App 打不开
pub fn relocate(data: &Path, downloads: &Path) {
    match run(data, downloads) {
        Ok(0) => {}
        Ok(n) => tracing::info!("数据目录换了位置，改了 {n} 处记着的路径"),
        Err(e) => tracing::warn!("数据目录换了位置，记着的路径没改成：{e:#}"),
    }
}

fn text(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('/').to_string()
}

/// 两个位置去掉后面相同的那几截，剩下前面不一样的部分：(旧的, 新的)。
/// `…/A1B2/Library/Application Support/Captae/data` 和 `…/C3D4/Library/Application Support/Captae/data` → (`…/A1B2`, `…/C3D4`)。
/// 一样的回 None
fn base_of(old: &str, new: &str) -> Option<(String, String)> {
    if old == new || old.is_empty() || new.is_empty() {
        return None;
    }
    let (a, b): (Vec<Component>, Vec<Component>) = (Path::new(old).components().collect(), Path::new(new).components().collect());
    let same = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
    let cut = |v: &[Component]| v[..v.len() - same].iter().collect::<PathBuf>();
    let (o, n) = (text(&cut(&a)), text(&cut(&b)));
    (!o.is_empty() && !n.is_empty() && o != "/" && n != "/").then_some((o, n))
}

/// `s` 是不是 `old` 下面的路径（或者就是它）；是的话回换到 `new` 下面的样子
fn moved(s: &str, old: &str, new: &str) -> Option<String> {
    let rest = s.strip_prefix(old)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{new}{rest}"))
}

/// 没有记录时从素材库里记着的路径推旧位置：找不在现在的目录下面、但带着同样两截目录名的路径，换过去以后文件确实在才算数
fn infer(db: &rusqlite::Connection, now: &Roots) -> Vec<(String, String)> {
    let tail = |root: &str| {
        let c: Vec<_> = Path::new(root).components().rev().take(2).collect();
        (c.len() == 2).then(|| format!("/{}/", c.iter().rev().collect::<PathBuf>().to_string_lossy()))
    };
    let stored: Vec<String> = db
        .prepare("SELECT path FROM assets UNION ALL SELECT thumb FROM assets WHERE thumb IS NOT NULL")
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0)).map(|rows| rows.filter_map(Result::ok).collect()))
        .unwrap_or_default();
    let mut out: Vec<(String, String)> = vec![];
    for root in [&now.downloads, &now.data] {
        let Some(tail) = tail(root) else { continue };
        for p in &stored {
            if moved(p, root, root).is_some() || out.iter().any(|(o, _)| moved(p, o, o).is_some()) {
                continue;
            }
            let Some(i) = p.find(&tail) else { continue };
            let old_root = &p[..i + tail.len() - 1];
            let Some((o, n)) = base_of(old_root, root) else { continue };
            if moved(p, &o, &n).is_some_and(|to| Path::new(&to).exists()) {
                out.push((o, n));
                break;
            }
        }
    }
    out
}

fn fix_json(v: &mut Value, moves: &[(String, String)]) -> usize {
    match v {
        Value::String(s) => match moves.iter().find_map(|(o, n)| moved(s, o, n)) {
            Some(to) => {
                *s = to;
                1
            }
            None => 0,
        },
        Value::Array(a) => a.iter_mut().map(|x| fix_json(x, moves)).sum(),
        Value::Object(m) => m.values_mut().map(|x| fix_json(x, moves)).sum(),
        _ => 0,
    }
}

fn run(data: &Path, downloads: &Path) -> anyhow::Result<usize> {
    let file = data.join("roots.json");
    let now = Roots { data: text(data), downloads: text(downloads) };
    let old: Option<Roots> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    if old.as_ref() == Some(&now) {
        return Ok(0);
    }
    let dbp = data.join("library.sqlite");
    let db = if dbp.is_file() { Some(rusqlite::Connection::open(&dbp)?) } else { None };
    let mut moves: Vec<(String, String)> = match (&old, &db) {
        (Some(o), _) => [base_of(&o.data, &now.data), base_of(&o.downloads, &now.downloads)].into_iter().flatten().collect(),
        (None, Some(db)) => infer(db, &now),
        (None, None) => vec![],
    };
    moves.dedup();
    let mut n = 0;
    if !moves.is_empty() {
        if let Some(db) = &db {
            // 素材库里没有这张表（库是空的、还没建过）时什么都不用改
            let has = db.prepare("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'assets'")?.exists([])?;
            if has {
                let tx = db.unchecked_transaction()?;
                for (o, to) in &moves {
                    let (o, to) = (format!("{o}/"), format!("{to}/"));
                    let len = o.chars().count() as i64;
                    for col in ["path", "thumb"] {
                        // 新位置那一条已经在了（不该有）就留着旧的不动，不让唯一性把整件事卡住
                        n += tx.execute(&format!("UPDATE OR IGNORE assets SET {col} = ?2 || substr({col}, ?3) WHERE substr({col}, 1, ?4) = ?1"), params![o, to, len + 1, len])?;
                    }
                }
                tx.commit()?;
            }
        }
        // 数据目录里的记录：队列（没下完的任务写到哪）、「存到手机」的记录、等电脑上线的任务、这台手机自己的偏好
        for f in ["queue.json", "mobile.json", "remote/saves.json", "remote/pending.json"] {
            let p = data.join(f);
            let Some(mut v) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
            let k = fix_json(&mut v, &moves);
            if k > 0 {
                let tmp = p.with_extension("json.relocating");
                std::fs::write(&tmp, serde_json::to_vec(&v)?)?;
                std::fs::rename(&tmp, &p)?;
                n += k;
            }
        }
    }
    drop(db);
    std::fs::write(&file, serde_json::to_vec(&now)?)?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bases_and_prefixes() {
        let a = "/var/mobile/Containers/Data/Application/A1B2/Library/Application Support/Captae/data";
        let b = "/var/mobile/Containers/Data/Application/C3D4/Library/Application Support/Captae/data";
        assert_eq!(base_of(a, b), Some(("/var/mobile/Containers/Data/Application/A1B2".into(), "/var/mobile/Containers/Data/Application/C3D4".into())));
        assert_eq!(base_of(a, a), None);
        // 只认整截：`/x/A1` 不是 `/x/A12/…` 的上级
        assert_eq!(moved("/x/A1/f.mp4", "/x/A1", "/y"), Some("/y/f.mp4".into()));
        assert_eq!(moved("/x/A12/f.mp4", "/x/A1", "/y"), None);
        assert_eq!(moved("/x/A1", "/x/A1", "/y"), Some("/y".into()));
        let mut v = serde_json::json!([{"path": "/x/A1/dl/a.mp4", "url": "https://a.example/x/A1/dl", "n": 3, "deep": {"thumb": "/x/A1/data/thumbs/1.jpg"}}]);
        assert_eq!(fix_json(&mut v, &[("/x/A1".into(), "/y/B2".into())]), 2);
        assert_eq!(v, serde_json::json!([{"path": "/y/B2/dl/a.mp4", "url": "https://a.example/x/A1/dl", "n": 3, "deep": {"thumb": "/y/B2/data/thumbs/1.jpg"}}]));
    }
}
