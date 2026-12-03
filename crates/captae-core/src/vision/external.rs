//! 把单文件的 ONNX 模型改存成「图 + 外部数据文件」。内容不变，只是存法变了。
//!
//! 为什么（`work/1.0/spikes/s2/RESULT.md` 第 12 节第 5 条）：单文件的模型会被 ONNX Runtime 整个读进内存再拷一份，
//! 文字塔（词表有 25.6 万个词）int8 版占 858 MB。改成外部数据以后运行库把数据文件映射进来、用到哪页读哪页，降到 361 MB，输出一位不差。
//! S2 是用 Python 的 `onnx` 包改的（`scripts/to_external.py`）；应用里不能指望有 Python，这里照 protobuf 的线格式自己改：
//!
//! ```text
//! ModelProto { …, graph = 7: GraphProto { …, initializer = 5: TensorProto { …, raw_data = 9, external_data = 13, data_location = 14 } } }
//! ```
//!
//! 只动 `graph.initializer` 里 `raw_data` 不小于 [`MIN_BYTES`] 的张量：把 `raw_data` 搬进数据文件，原地换成
//! `external_data`（location、offset、length 三条）和 `data_location = EXTERNAL`。别的字段原样照抄，不解释它们的意思。
//! 一边读一边写，不把几百 MB 的模型整个读进内存（图的部分攒在内存里，搬走数据以后只有几 MB）。

use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

/// 小于这个字节数的张量留在图里（和 S2 的 `size_threshold=1024` 一样）
pub const MIN_BYTES: u64 = 1024;
/// 大张量在数据文件里按这个数对齐（各系统映射文件的粒度最大是 Windows 的 64 KB），小的不对齐
const ALIGN: u64 = 65536;
const ALIGN_FROM: u64 = 1 << 20;

/// protobuf 的四种线类型
const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const LEN: u8 = 2;
const FIXED32: u8 = 5;

/// 改存的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// 搬出去几个张量
    pub tensors: usize,
    /// 数据文件多大
    pub data_bytes: u64,
    /// 图文件多大
    pub graph_bytes: u64,
}

/// 一边读一边记读到哪了
struct Rd<R: Read> {
    r: R,
    pos: u64,
}

impl<R: Read> Rd<R> {
    fn byte(&mut self) -> Result<Option<u8>> {
        let mut b = [0u8; 1];
        match self.r.read(&mut b)? {
            0 => Ok(None),
            _ => {
                self.pos += 1;
                Ok(Some(b[0]))
            }
        }
    }

    /// 读一个 varint。文件正好在这里结束时回 None
    fn varint(&mut self) -> Result<Option<u64>> {
        let mut v = 0u64;
        for i in 0..10 {
            let Some(b) = self.byte()? else {
                if i == 0 {
                    return Ok(None);
                }
                bail!("模型文件在一个数中间断了");
            };
            v |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 {
                return Ok(Some(v));
            }
        }
        bail!("模型文件里有一个太长的数")
    }

    fn need_varint(&mut self) -> Result<u64> {
        self.varint()?.context("模型文件不完整")
    }

    #[cfg(test)]
    fn take(&mut self, n: u64) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        self.copy(n, &mut v)?;
        Ok(v)
    }

    /// 把接下来的 n 个字节拷到 `w`
    fn copy(&mut self, n: u64, w: &mut impl Write) -> Result<()> {
        let got = std::io::copy(&mut (&mut self.r).take(n), w)?;
        self.pos += got;
        if got != n {
            bail!("模型文件不完整");
        }
        Ok(())
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_tag(out: &mut Vec<u8>, field: u64, wire: u8) {
    put_varint(out, (field << 3) | wire as u64);
}

fn put_len(out: &mut Vec<u8>, field: u64, body: &[u8]) {
    put_tag(out, field, LEN);
    put_varint(out, body.len() as u64);
    out.extend_from_slice(body);
}

/// `external_data` 的一条：StringStringEntryProto { key = 1, value = 2 }
fn put_entry(out: &mut Vec<u8>, key: &str, value: &str) {
    let mut e = Vec::with_capacity(key.len() + value.len() + 4);
    put_len(&mut e, 1, key.as_bytes());
    put_len(&mut e, 2, value.as_bytes());
    put_len(out, 13, &e);
}

/// 把一个不用改的字段原样抄进 `out`（标签已经读过，是 `field` / `wire`）
fn copy_field<R: Read>(rd: &mut Rd<R>, field: u64, wire: u8, out: &mut Vec<u8>) -> Result<()> {
    put_tag(out, field, wire);
    match wire {
        VARINT => put_varint(out, rd.need_varint()?),
        FIXED64 => rd.copy(8, out)?,
        FIXED32 => rd.copy(4, out)?,
        LEN => {
            let n = rd.need_varint()?;
            put_varint(out, n);
            rd.copy(n, out)?;
        }
        w => bail!("模型文件里有不认识的线类型 {w}"),
    }
    Ok(())
}

/// 数据文件：记着写到哪了
struct Data<W: Write> {
    w: W,
    pos: u64,
    name: String,
}

/// 读一个张量（TensorProto，长 `len`），回它的新写法。`raw_data` 够大就搬进数据文件
fn tensor<R: Read, W: Write>(rd: &mut Rd<R>, len: u64, data: &mut Data<W>, moved: &mut usize) -> Result<Vec<u8>> {
    let end = rd.pos + len;
    let mut out = Vec::new();
    let mut ext: Option<(u64, u64)> = None;
    while rd.pos < end {
        let tag = rd.need_varint()?;
        let (field, wire) = (tag >> 3, (tag & 7) as u8);
        if field == 9 && wire == LEN {
            let n = rd.need_varint()?;
            if n >= MIN_BYTES && ext.is_none() {
                if n >= ALIGN_FROM && data.pos % ALIGN != 0 {
                    let pad = ALIGN - data.pos % ALIGN;
                    std::io::copy(&mut std::io::repeat(0).take(pad), &mut data.w)?;
                    data.pos += pad;
                }
                rd.copy(n, &mut data.w)?;
                ext = Some((data.pos, n));
                data.pos += n;
                continue;
            }
            put_tag(&mut out, 9, LEN);
            put_varint(&mut out, n);
            rd.copy(n, &mut out)?;
        } else if ext.is_some() && (field == 13 || field == 14) {
            // 搬出去以后这两个字段由下面重新写；原来有的（不该有）丢掉
            copy_field(rd, field, wire, &mut Vec::new())?;
        } else {
            copy_field(rd, field, wire, &mut out)?;
        }
    }
    if rd.pos != end {
        bail!("模型文件里一个张量的长度对不上");
    }
    if let Some((offset, length)) = ext {
        put_entry(&mut out, "location", &data.name);
        put_entry(&mut out, "offset", &offset.to_string());
        put_entry(&mut out, "length", &length.to_string());
        // data_location = EXTERNAL（1）
        put_tag(&mut out, 14, VARINT);
        put_varint(&mut out, 1);
        *moved += 1;
    }
    Ok(out)
}

/// 读图（GraphProto，长 `len`），回它的新写法
fn graph<R: Read, W: Write>(rd: &mut Rd<R>, len: u64, data: &mut Data<W>, moved: &mut usize) -> Result<Vec<u8>> {
    let end = rd.pos + len;
    let mut out = Vec::new();
    while rd.pos < end {
        let tag = rd.need_varint()?;
        let (field, wire) = (tag >> 3, (tag & 7) as u8);
        if field == 5 && wire == LEN {
            let n = rd.need_varint()?;
            let t = tensor(rd, n, data, moved)?;
            put_len(&mut out, 5, &t);
        } else {
            copy_field(rd, field, wire, &mut out)?;
        }
    }
    if rd.pos != end {
        bail!("模型文件里图的长度对不上");
    }
    Ok(out)
}

/// 把 `src`（单文件的 .onnx）改存成 `dst`（图）和 `dst` 旁边的 `<dst 的文件名>_data`（数据）。
/// 两个文件先写成 `.tmp` 再改名：中途断了不会留下一个读得出来、但缺一半的模型。同步的，放在 `spawn_blocking` 里调
pub fn convert(src: &Path, dst: &Path) -> Result<Report> {
    let name = dst.file_name().and_then(|n| n.to_str()).context("模型文件名不对")?;
    let data_name = format!("{name}_data");
    let data_path = dst.with_file_name(&data_name);
    let (tmp_graph, tmp_data) = (dst.with_file_name(format!("{name}.tmp")), dst.with_file_name(format!("{data_name}.tmp")));
    let run = || -> Result<Report> {
        let mut rd = Rd { r: BufReader::with_capacity(1 << 20, File::open(src).with_context(|| format!("打不开 {}", src.display()))?), pos: 0 };
        let mut data = Data { w: BufWriter::with_capacity(1 << 20, File::create(&tmp_data)?), pos: 0, name: data_name.clone() };
        let mut out = BufWriter::new(File::create(&tmp_graph)?);
        let mut moved = 0;
        let mut graph_bytes = 0u64;
        while let Some(tag) = rd.varint()? {
            let (field, wire) = (tag >> 3, (tag & 7) as u8);
            let mut buf = Vec::new();
            if field == 7 && wire == LEN {
                let n = rd.need_varint()?;
                let g = graph(&mut rd, n, &mut data, &mut moved)?;
                put_len(&mut buf, 7, &g);
            } else {
                copy_field(&mut rd, field, wire, &mut buf)?;
            }
            graph_bytes += buf.len() as u64;
            out.write_all(&buf)?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        data.w.flush()?;
        data.w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(Report { tensors: moved, data_bytes: data.pos, graph_bytes })
    };
    match run() {
        Ok(r) => {
            // 先放数据、再放图：图在，数据就一定在
            std::fs::rename(&tmp_data, &data_path)?;
            std::fs::rename(&tmp_graph, dst)?;
            Ok(r)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_graph);
            let _ = std::fs::remove_file(&tmp_data);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 手写一个最小的模型：ir_version、图（一个节点、一大一小两个张量、图名）、图后面再跟一个字段
    fn tiny(big: &[u8], small: &[u8]) -> Vec<u8> {
        let tensor = |name: &str, raw: &[u8]| {
            let mut t = Vec::new();
            put_tag(&mut t, 1, VARINT); // dims
            put_varint(&mut t, raw.len() as u64);
            put_tag(&mut t, 2, VARINT); // data_type = INT8
            put_varint(&mut t, 3);
            put_len(&mut t, 8, name.as_bytes());
            put_len(&mut t, 9, raw);
            t
        };
        let mut g = Vec::new();
        put_len(&mut g, 1, b"\x0a\x01x\x12\x01y\x22\x08Identity"); // 一个节点，当成不透明的字节
        put_len(&mut g, 2, b"g");
        put_len(&mut g, 5, &tensor("big", big));
        put_len(&mut g, 5, &tensor("small", small));
        let mut m = Vec::new();
        put_tag(&mut m, 1, VARINT);
        put_varint(&mut m, 9);
        put_len(&mut m, 7, &g);
        put_len(&mut m, 2, b"captae-test"); // producer_name，放在图后面
        put_tag(&mut m, 5, VARINT); // model_version（多字节的 varint）
        put_varint(&mut m, 300);
        m
    }

    /// 把模型读回成（字段号，线类型，内容）的列表（一层）
    fn fields(b: &[u8]) -> Vec<(u64, u8, Vec<u8>)> {
        let mut rd = Rd { r: b, pos: 0 };
        let mut v = vec![];
        while let Some(tag) = rd.varint().unwrap() {
            let (f, w) = (tag >> 3, (tag & 7) as u8);
            let body = match w {
                VARINT => rd.need_varint().unwrap().to_le_bytes().to_vec(),
                LEN => {
                    let n = rd.need_varint().unwrap();
                    rd.take(n).unwrap()
                }
                FIXED64 => rd.take(8).unwrap(),
                _ => rd.take(4).unwrap(),
            };
            v.push((f, w, body));
        }
        v
    }

    #[test]
    fn moves_big_raw_data_out_and_keeps_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let big: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let small = vec![7u8; 100];
        let src = dir.path().join("m.onnx");
        std::fs::write(&src, tiny(&big, &small)).unwrap();
        let dst = dir.path().join("out.onnx");
        let r = convert(&src, &dst).unwrap();
        assert_eq!(r.tensors, 1);
        assert_eq!(r.data_bytes, 5000);
        assert_eq!(std::fs::read(dir.path().join("out.onnx_data")).unwrap(), big);
        assert!(!dir.path().join("out.onnx.tmp").exists() && !dir.path().join("out.onnx_data.tmp").exists());

        let out = std::fs::read(&dst).unwrap();
        assert_eq!(out.len() as u64, r.graph_bytes);
        let top = fields(&out);
        // 顶层：字段的先后和内容都没变，只有图变了
        assert_eq!(top.iter().map(|f| f.0).collect::<Vec<_>>(), vec![1, 7, 2, 5]);
        assert_eq!(top[2].2, b"captae-test");
        assert_eq!(u64::from_le_bytes(top[3].2.clone().try_into().unwrap()), 300);
        let g = fields(&top[1].2);
        assert_eq!(g.iter().map(|f| f.0).collect::<Vec<_>>(), vec![1, 2, 5, 5]);
        assert_eq!(g[0].2, b"\x0a\x01x\x12\x01y\x22\x08Identity");
        // 大的张量：没有 raw_data 了，多了三条 external_data 和 data_location = 1
        let t = fields(&g[2].2);
        assert!(!t.iter().any(|f| f.0 == 9));
        assert_eq!(t.iter().find(|f| f.0 == 8).unwrap().2, b"big");
        let ext: Vec<(String, String)> = t
            .iter()
            .filter(|f| f.0 == 13)
            .map(|f| {
                let e = fields(&f.2);
                (String::from_utf8(e[0].2.clone()).unwrap(), String::from_utf8(e[1].2.clone()).unwrap())
            })
            .collect();
        assert_eq!(ext, vec![("location".into(), "out.onnx_data".into()), ("offset".into(), "0".into()), ("length".into(), "5000".into())]);
        assert_eq!(t.iter().find(|f| f.0 == 14).unwrap().2[0], 1);
        // 小的张量原样留在图里
        let t = fields(&g[3].2);
        assert_eq!(t.iter().find(|f| f.0 == 9).unwrap().2, small);
        assert!(!t.iter().any(|f| f.0 == 13 || f.0 == 14));
    }

    #[test]
    fn large_tensors_are_aligned_in_the_data_file() {
        let dir = tempfile::tempdir().unwrap();
        // 先一个 2000 字节的，再一个 1 MB 多的：后一个从 64 KB 的整数倍开始
        let mut g = Vec::new();
        for (name, n) in [("a", 2000usize), ("b", (1 << 20) + 5)] {
            let mut t = Vec::new();
            put_len(&mut t, 8, name.as_bytes());
            put_len(&mut t, 9, &vec![name.as_bytes()[0]; n]);
            put_len(&mut g, 5, &t);
        }
        let mut m = Vec::new();
        put_len(&mut m, 7, &g);
        let src = dir.path().join("m.onnx");
        std::fs::write(&src, m).unwrap();
        let dst = dir.path().join("x.onnx");
        let r = convert(&src, &dst).unwrap();
        assert_eq!(r.tensors, 2);
        assert_eq!(r.data_bytes, 65536 + (1 << 20) + 5);
        let d = std::fs::read(dir.path().join("x.onnx_data")).unwrap();
        assert!(d[..2000].iter().all(|b| *b == b'a') && d[2000..65536].iter().all(|b| *b == 0) && d[65536..].iter().all(|b| *b == b'b'));
    }

    #[test]
    fn a_truncated_file_fails_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = tiny(&vec![1u8; 4000], &[2u8; 10]);
        b.truncate(b.len() / 2);
        let src = dir.path().join("m.onnx");
        std::fs::write(&src, b).unwrap();
        let dst = dir.path().join("out.onnx");
        assert!(convert(&src, &dst).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "只剩原来那个文件");
    }
}
