//! 写 .m4a / .m4v 的 MP4 标签（`ilst`）：「音乐」加进去时照单全收（S2 读回来都对）。
//! 歌词只写纯文本（`©lyr`）：Apple Music 对本地文件只显示纯文本，写 LRC 会把时间戳原样显示出来。

use super::MusicMeta;
use anyhow::{Context, Result};
use lofty::config::WriteOptions;
use lofty::mp4::{AdvisoryRating, Atom, AtomData, AtomIdent, DataType, Ilst};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{Accessor, TagExt};
use std::path::Path;

pub struct Tags<'a> {
    pub meta: &'a MusicMeta,
    /// 封面（JPEG）
    pub cover: Option<Vec<u8>>,
    /// 纯文本歌词
    pub lyrics: Option<String>,
    /// 音乐视频（`stik` 写 6，「音乐」放进「音乐视频」）
    pub video: bool,
    /// 注释：来源网页
    pub comment: String,
}

fn text(ilst: &mut Ilst, id: &[u8; 4], v: &str) {
    if !v.trim().is_empty() {
        ilst.replace_atom(Atom::new(AtomIdent::Fourcc(*id), AtomData::UTF8(v.trim().to_string())));
    }
}

/// 把标签写进文件（文件原来的标签整个换掉）
pub fn write(path: &Path, t: &Tags) -> Result<()> {
    let m = t.meta;
    let mut ilst = Ilst::new();
    if !m.title.trim().is_empty() {
        ilst.set_title(m.title.trim().to_string());
    }
    if !m.artist.trim().is_empty() {
        ilst.set_artist(m.artist.trim().to_string());
    }
    if !m.album.trim().is_empty() {
        ilst.set_album(m.album.trim().to_string());
    }
    if !m.genre.trim().is_empty() {
        ilst.set_genre(m.genre.trim().to_string());
    }
    if !t.comment.is_empty() {
        ilst.set_comment(t.comment.clone());
    }
    text(&mut ilst, b"aART", &m.album_artist);
    text(&mut ilst, b"\xa9day", &m.year);
    text(&mut ilst, b"\xa9wrt", &m.composer);
    text(&mut ilst, b"\xa9too", "Captae");
    if let Some(l) = t.lyrics.as_deref().filter(|l| !l.trim().is_empty()) {
        text(&mut ilst, b"\xa9lyr", l);
    }
    // 曲序、碟号自己按 iTunes 的格式写：trkn 8 个字节（保留 2、第几首 2、共几首 2、保留 2），disk 6 个字节。
    // lofty 的 set_track 写的 trkn 只有 6 个字节，ffmpeg 读得出、「音乐」读成 0（M1 在虚拟机里实测）
    let pair = |n: u32, of: u32, len: usize| {
        let (n, of) = (n.min(u16::MAX as u32) as u16, if of >= n { of.min(u16::MAX as u32) as u16 } else { 0 });
        let mut b = vec![0u8; len];
        b[2..4].copy_from_slice(&n.to_be_bytes());
        b[4..6].copy_from_slice(&of.to_be_bytes());
        b
    };
    if let Some([n, of]) = m.track.filter(|t| t[0] > 0) {
        ilst.replace_atom(Atom::new(AtomIdent::Fourcc(*b"trkn"), AtomData::Unknown { code: DataType::Reserved, data: pair(n, of, 8) }));
    }
    if let Some([n, of]) = m.disc.filter(|t| t[0] > 0) {
        ilst.replace_atom(Atom::new(AtomIdent::Fourcc(*b"disk"), AtomData::Unknown { code: DataType::Reserved, data: pair(n, of, 6) }));
    }
    if let Some(e) = m.explicit {
        ilst.set_advisory_rating(if e { AdvisoryRating::Explicit } else { AdvisoryRating::Inoffensive });
    }
    // 媒体类型：1 音乐，6 音乐视频。iTunes 写的是 1 个字节（lofty 的 SignedInteger 写 4 个字节，ffmpeg、「音乐」只读第一个字节，读成 0）
    ilst.replace_atom(Atom::new(AtomIdent::Fourcc(*b"stik"), AtomData::Unknown { code: DataType::BeSignedInteger, data: vec![if t.video { 6 } else { 1 }] }));
    if let Some(isrc) = m.isrc.as_deref().filter(|s| !s.trim().is_empty()) {
        ilst.replace_atom(Atom::new(AtomIdent::Freeform { mean: "com.apple.iTunes".into(), name: "ISRC".into() }, AtomData::UTF8(isrc.trim().to_string())));
    }
    if let Some(c) = &t.cover {
        ilst.insert_picture(Picture::unchecked(c.clone()).pic_type(PictureType::CoverFront).mime_type(MimeType::Jpeg).build());
    }
    ilst.save_to_path(path, WriteOptions::default()).with_context(|| crate::tr!("写歌曲信息失败：{path}", path = path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lofty::file::TaggedFileExt;

    #[tokio::test]
    async fn writes_and_reads_back() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("t.m4a");
        if !crate::music::media::tests::make(&["-f", "lavfi", "-i", "sine=d=2", "-c:a", "aac", "-f", "ipod"], &f) {
            return eprintln!("skip: 没有 ffmpeg");
        }
        let cover = d.path().join("c.jpg");
        assert!(crate::music::media::tests::make(&["-f", "lavfi", "-i", "testsrc=size=64x64", "-frames:v", "1"], &cover));
        let meta = MusicMeta {
            title: "晴天".into(),
            artist: "周杰伦".into(),
            album_artist: "周杰伦".into(),
            album: "叶惠美".into(),
            year: "2003".into(),
            genre: "流行".into(),
            composer: "周杰伦".into(),
            track: Some([3, 11]),
            disc: Some([1, 1]),
            explicit: Some(false),
            isrc: Some("TWK970300503".into()),
            ..Default::default()
        };
        write(&f, &Tags { meta: &meta, cover: Some(std::fs::read(&cover).unwrap()), lyrics: Some("故事的小黄花\n从出生那年就飘着\n\n童年的荡秋千".into()), video: false, comment: "https://example.com/v".into() }).unwrap();
        // ffprobe 读回来
        let out = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags", "-of", "json"]).arg(&f).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let tags = &v["format"]["tags"];
        assert_eq!(tags["title"], "晴天");
        assert_eq!(tags["artist"], "周杰伦");
        assert_eq!(tags["album_artist"], "周杰伦");
        assert_eq!(tags["album"], "叶惠美");
        assert_eq!(tags["date"], "2003");
        assert_eq!(tags["genre"], "流行");
        assert_eq!(tags["composer"], "周杰伦");
        assert_eq!(tags["track"], "3/11");
        assert_eq!(tags["disc"], "1/1");
        assert_eq!(tags["lyrics"], "故事的小黄花\n从出生那年就飘着\n\n童年的荡秋千");
        assert_eq!(tags["media_type"], "1");
        assert_eq!(tags["encoder"], "Captae");
        assert_eq!(tags["ISRC"], "TWK970300503");
        // trkn 是 8 个字节、disk 是 6 个字节（和 iTunes、ffmpeg 写的一样，「音乐」才读得出曲序）
        let raw = std::fs::read(&f).unwrap();
        let at = |name: &[u8]| raw.windows(4).position(|w| w == name).unwrap();
        // 「trkn」后面紧跟 data 原子：大小（4）「data」（4）类型和标志（4）地区（4）内容
        let t = at(b"trkn");
        assert_eq!(&raw[t + 8..t + 12], b"data");
        assert_eq!(u32::from_be_bytes(raw[t + 4..t + 8].try_into().unwrap()), 24, "data 原子 16 字节的头 + 8 字节内容");
        assert_eq!(&raw[t + 20..t + 28], &[0, 0, 0, 3, 0, 11, 0, 0]);
        let d = at(b"disk");
        assert_eq!(u32::from_be_bytes(raw[d + 4..d + 8].try_into().unwrap()), 22, "disk 是 6 字节内容");
        // lofty 读回来：封面在
        let tf = lofty::read_from_path(&f).unwrap();
        let tag = tf.primary_tag().unwrap();
        assert_eq!(tag.pictures().len(), 1);
        assert_eq!(tag.pictures()[0].mime_type(), Some(&MimeType::Jpeg));
        // 音乐视频
        write(&f, &Tags { meta: &meta, cover: None, lyrics: None, video: true, comment: String::new() }).unwrap();
        let out = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "format_tags=media_type,lyrics", "-of", "json"]).arg(&f).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["format"]["tags"]["media_type"], "6");
        assert!(v["format"]["tags"]["lyrics"].is_null(), "整个换掉，旧的歌词不留");
    }
}
