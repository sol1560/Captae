//! 存储接口的测试：对着本机起的一个假的 S3（只认路径风格，会数请求、能让某一步出错），不连外网。
//! 真的 S3 实现（MinIO）在容器里的端到端脚本里测，签名的算法在 `s3.rs` 里对着 AWS 文档的例子核对。

use super::fake::{start as fake, ACCESS_KEY, BUCKET, SECRET_KEY};
use super::*;
use crate::library::NewAsset;
use crate::Options;

fn cfg(endpoint: &str, gateway: bool) -> S3Config {
    S3Config {
        endpoint: endpoint.into(),
        public_endpoint: Some("https://media.example.com".into()),
        bucket: BUCKET.into(),
        region: "auto".into(),
        prefix: String::new(),
        path_style: true,
        access_key: if gateway { String::new() } else { ACCESS_KEY.into() },
        secret_key: if gateway { String::new() } else { SECRET_KEY.into() },
        gateway,
        provider: "测试".into(),
        part_size: 5 << 20,
        url_ttl: 600,
    }
}

async fn server(dir: &Path, c: S3Config) -> Core {
    let core = Core::open_server_with(Options { paths: Paths::portable(dir), sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner), Config::S3(c)).await.unwrap();
    // 测试里不等：失败了马上再试一次
    core.storage().set_retry(vec![Duration::from_millis(1)]);
    core
}

/// 往保存位置里放一个文件（和它的封面），记进素材库。内容按 seed 生成，核对时好认
fn asset(core: &Core, name: &str, size: usize, seed: u8) -> (i64, PathBuf, PathBuf, Vec<u8>) {
    let bytes: Vec<u8> = (0..size).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect();
    let p = core.paths.movies.join(name);
    std::fs::write(&p, &bytes).unwrap();
    let t = core.paths.thumbs.join(format!("{name}.jpg"));
    std::fs::write(&t, b"jpeg").unwrap();
    let id = core.lib.add(&NewAsset { kind: "video".into(), title: name.into(), path: p.clone(), format: "MP4".into(), size: size as u64, thumb: Some(t.clone()), ..Default::default() }).unwrap();
    (id, p, t, bytes)
}

#[test]
fn keys_come_from_paths() {
    let paths = Paths::portable(Path::new("/data"));
    assert_eq!(key_of(&paths, Path::new("/data/Movies/a b.mp4")).as_deref(), Some("files/Movies/a b.mp4"));
    assert_eq!(key_of(&paths, Path::new("/data/Music/专辑/01.mp3")).as_deref(), Some("files/Music/专辑/01.mp3"));
    assert_eq!(key_of(&paths, Path::new("/data/Pictures/x.jpg")).as_deref(), Some("files/Pictures/x.jpg"));
    assert_eq!(key_of(&paths, Path::new("/data/Documents/p.html")).as_deref(), Some("files/Documents/p.html"));
    assert_eq!(key_of(&paths, Path::new("/data/data/thumbs/1.jpg")).as_deref(), Some("thumbs/1.jpg"));
    // 库、设置、临时目录、保存位置以外的、带 .. 的：都不是对象
    for p in ["/data/data/library.sqlite", "/data/data/work/x.part", "/etc/passwd", "/data/Movies", "/data/Movies/../data/library.sqlite", "Movies/a.mp4"] {
        assert_eq!(key_of(&paths, Path::new(p)), None, "{p}");
    }
    assert_eq!(content_type(Path::new("a.MP4")), "video/mp4");
    assert_eq!(content_type(Path::new("a.html")), "application/octet-stream");
}

/// 传上去、核对、删本地的；「在不在」问存储；限时地址；删
#[tokio::test]
async fn stash_uploads_then_removes_the_local_copy() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, t, bytes) = asset(&core, "a b.mp4", 300_000, 7);
    assert!(core.lib.get(id).unwrap().unwrap().exists);
    assert_eq!(core.file_url(&p, false).await.unwrap(), None, "还没传上去时没有限时地址");

    let seen = Arc::new(Mutex::new(vec![]));
    let s2 = seen.clone();
    assert!(core.stash(id, Some(Arc::new(move |sent, total| s2.lock().unwrap().push((sent, total))))).await.unwrap());
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/a b.mp4"), Some(&bytes));
    assert_eq!(f.objects.lock().unwrap().get("thumbs/a b.mp4.jpg").map(Vec::len), Some(4));
    assert!(!p.exists(), "传上去以后本地的删掉了");
    assert!(t.exists(), "封面本地留着当缓存");
    assert_eq!(f.unsigned.load(Ordering::SeqCst), 0, "直接用密钥时每个请求都签了名");
    let prog = seen.lock().unwrap().clone();
    assert!(prog.len() >= 2 && prog.last() == Some(&(300_000, 300_000)) && prog.windows(2).all(|w| w[0].0 <= w[1].0), "{prog:?}");

    // 在不在：问存储
    let a = core.lib.get(id).unwrap().unwrap();
    assert!(a.exists && !a.path.exists());
    assert_eq!(core.stored(&p).map(|s| (s.key, s.size)), Some(("files/Movies/a b.mp4".into(), 300_000)));
    assert_eq!(core.file_len(&p), Some(300_000));
    assert_eq!(core.storage().uploading(), 0);

    // 限时地址：指到浏览器够得着的那个地址，带签名；按下载给的带文件名
    let u = core.file_url(&p, false).await.unwrap().unwrap();
    assert!(u.starts_with("https://media.example.com/captae-test/files/Movies/a%20b.mp4?X-Amz-Algorithm=AWS4-HMAC-SHA256") && u.contains("X-Amz-Expires=600") && u.contains("X-Amz-Signature="), "{u}");
    let d = core.file_url(&p, true).await.unwrap().unwrap();
    assert!(d.contains("response-content-disposition=attachment"), "{d}");
    assert_eq!(core.storage().info().unwrap().url_origin.as_deref(), Some("https://media.example.com"));

    // 再传一次：什么都不用做
    let puts = f.count("PUT");
    assert!(!core.stash(id, None).await.unwrap());
    assert_eq!(f.count("PUT"), puts);

    // 读一段（服务器转一道时用）
    let (s, resp) = core.file_open(&p, Some("bytes=10-19")).await.unwrap().unwrap();
    assert_eq!((s.size, resp.status().as_u16()), (300_000, 206));
    assert_eq!(resp.bytes().await.unwrap().as_ref(), &bytes[10..20]);

    // 删
    core.file_delete(&p).await.unwrap();
    assert!(!f.objects.lock().unwrap().contains_key("files/Movies/a b.mp4"));
    assert!(!core.lib.get(id).unwrap().unwrap().exists && core.stored(&p).is_none());
    assert_eq!(core.file_url(&p, false).await.unwrap(), None);
}

/// 传不成：本地那一份原样留着，素材还「在」；连上以后补传
#[tokio::test]
async fn a_failed_upload_keeps_the_local_copy() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, bytes) = asset(&core, "keep.mp4", 100_000, 3);
    f.fail_next("PUT", usize::MAX);
    let e = core.stash(id, None).await.unwrap_err();
    assert!(e.to_string().contains("500"), "{e:#}");
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "本地那一份没动");
    assert!(core.lib.get(id).unwrap().unwrap().exists && core.stored(&p).is_none());
    assert_eq!(core.storage().uploading(), 0);
    // 传上去了但那边的大小不对（HEAD 核对不过）：也不删本地的
    f.heal();
    f.fail_next("HEAD", usize::MAX);
    assert!(core.stash(id, None).await.is_err());
    assert!(p.exists() && core.stored(&p).is_none());
    // 好了以后补传
    f.heal();
    f.objects.lock().unwrap().clear();
    assert_eq!(core.stash_pending().await, 1);
    assert!(!p.exists() && core.lib.get(id).unwrap().unwrap().exists);
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/keep.mp4"), Some(&bytes));
}

/// 大文件分段传；传到一半断了，下次从断的地方接着传（传过的段不重传）
#[tokio::test]
async fn a_big_upload_resumes_where_it_stopped() {
    for no_list_parts in [false, true] {
        let (f, url) = fake().await;
        f.no_list_parts.store(no_list_parts, Ordering::SeqCst);
        let dir = tempfile::tempdir().unwrap();
        let core = server(dir.path(), cfg(&url, false)).await;
        // 12 MiB，5 MiB 一段：三段（5、5、2）
        let (id, p, _, bytes) = asset(&core, "big.mp4", 12 << 20, 11);
        f.fail_next("PART 2", usize::MAX);
        assert!(core.stash(id, None).await.is_err());
        assert!(p.exists(), "没传完，本地的留着");
        assert_eq!((f.count("PART 1"), f.count("PART 2"), f.count("PART 3")), (1, 2, 0), "第 2 段试了两次（一次重试）");
        assert_eq!(f.uploads.lock().unwrap().len(), 1, "那边还留着这次分段上传");
        let row = core.upload_row(&p).expect("传到哪记在库里");
        assert_eq!(row.parts.iter().map(|x| x.0).collect::<Vec<_>>(), [1]);

        // 换一个进程接着传（重新打开同一个数据目录）
        f.heal();
        let core2 = server(dir.path(), cfg(&url, false)).await;
        let seen = Arc::new(Mutex::new(vec![]));
        let s2 = seen.clone();
        assert!(core2.stash(id, Some(Arc::new(move |sent, _| s2.lock().unwrap().push(sent)))).await.unwrap());
        assert_eq!((f.count("PART 1"), f.count("PART 2"), f.count("PART 3")), (1, 3, 1), "第 1 段没有重传");
        assert_eq!(f.count("CREATE"), 1, "还是原来那一次分段上传");
        assert_eq!(f.count("LISTPARTS"), 1);
        assert!(seen.lock().unwrap().first().is_some_and(|x| *x > 5 << 20), "进度从第 1 段后面接着算");
        assert_eq!(f.objects.lock().unwrap().get("files/Movies/big.mp4").map(Vec::len), Some(bytes.len()));
        assert!(f.objects.lock().unwrap().get("files/Movies/big.mp4") == Some(&bytes));
        assert!(!p.exists() && core2.upload_row(&p).is_none() && f.uploads.lock().unwrap().is_empty());
    }
}

/// 那边的分段上传已经没了（过期被清）、文件变了：从头传，不拿旧的段去拼
#[tokio::test]
async fn a_stale_multipart_upload_starts_over() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, _) = asset(&core, "stale.mp4", 11 << 20, 5);
    f.fail_next("PART 3", usize::MAX);
    assert!(core.stash(id, None).await.is_err());
    // 那边把这次上传清掉了
    f.uploads.lock().unwrap().clear();
    f.heal();
    assert!(core.stash(id, None).await.unwrap());
    assert_eq!(f.count("CREATE"), 2);
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/stale.mp4").map(Vec::len), Some(11 << 20));

    // 文件传到一半以后被换成了另一个（大小变了）：旧的那次放弃
    let (id2, p2, _, _) = asset(&core, "changed.mp4", 11 << 20, 6);
    f.fail_next("PART 2", usize::MAX);
    assert!(core.stash(id2, None).await.is_err());
    f.heal();
    let fresh: Vec<u8> = vec![9u8; 100];
    std::fs::write(&p2, &fresh).unwrap();
    assert!(core.stash(id2, None).await.unwrap());
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/changed.mp4"), Some(&fresh));
    assert!(f.count("ABORT") >= 1 && f.uploads.lock().unwrap().is_empty() && core.upload_row(&p2).is_none());
    let _ = p;
}

/// 取回临时盘再清：拿着的时候不清，放手以后过一会儿清；临时盘不够明说
#[tokio::test]
async fn hold_fetches_then_sweeps() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, t, bytes) = asset(&core, "h.mp4", 200_000, 9);
    let before = std::fs::metadata(&p).unwrap().modified().unwrap();
    core.stash(id, None).await.unwrap();
    assert!(!p.exists());
    core.storage().set_keep(Duration::from_millis(80));

    // 临时盘不够：不取，说清楚要多少、剩多少
    core.storage().set_free_space(Arc::new(|_| Some(1000)));
    let gets = f.count("GET");
    let e = core.hold(&p).await.err().expect("临时盘不够要报错");
    assert!(e.to_string().contains("临时盘不够") && e.to_string().contains("200 KB"), "{e}");
    assert_eq!(f.count("GET"), gets, "没有去取");
    assert!(!p.exists());

    core.storage().set_free_space(Arc::new(|_| Some(10 << 30)));
    let h1 = core.hold(&p).await.unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), bytes);
    let after = std::fs::metadata(&p).unwrap().modified().unwrap();
    let diff = after.duration_since(before).unwrap_or_else(|e| e.duration());
    assert!(diff < Duration::from_millis(2), "修改时间放回了原来的：差 {diff:?}");
    // 同时再来一个：不重复取
    let h2 = core.hold_asset(id).await.unwrap();
    assert_eq!(f.count("GET"), gets + 1);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(core.storage_sweep().await, 0);
    assert!(p.exists(), "还有人拿着，不清");
    drop(h1);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(core.storage_sweep().await, 0);
    assert!(p.exists(), "还有一个人拿着");
    drop(h2);
    assert_eq!(core.storage_sweep().await, 0);
    assert!(p.exists(), "刚放手，还没放够久");
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(core.storage_sweep().await, 1);
    assert!(!p.exists() && core.lib.get(id).unwrap().unwrap().exists, "清掉了，素材还在（在对象存储里）");
    assert!(t.exists(), "封面不清");

    // 后台任务（转换、字幕这些都走 run_task）：跑的时候文件在，跑完过一会儿清
    let p2 = p.clone();
    let v = core.run_task("convert", "t".into(), Some(id), |_rep| async move { Ok(serde_json::json!({"there": p2.is_file()})) }).await.unwrap();
    assert_eq!(v["there"], true);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(core.storage_sweep().await, 1);
    // 任务里取不回来（对象存储出错）：任务失败，说清楚是哪一步
    f.fail_next("GET", usize::MAX);
    let e = core.run_task("convert", "t".into(), Some(id), |_rep| async move { Ok(serde_json::json!({})) }).await.unwrap_err();
    assert!(e.to_string().contains("从对象存储取回文件失败"), "{e:#}");
    assert!(!p.exists() && !PathBuf::from(format!("{}.captae-fetch", p.display())).exists(), "没取成不留半个文件");
    f.heal();

    // 不在对象存储里的路径、本地卷：空把手
    drop(core.hold(Path::new("/nonexistent/x.mp4")).await.unwrap());
    let d2 = tempfile::tempdir().unwrap();
    let local = Core::open_server(Options { paths: Paths::portable(d2.path()), sidecar_dir: None, restore: false }, Arc::new(crate::tools::DesktopRunner)).await.unwrap();
    assert!(!local.storage().is_remote() && local.storage().info().is_none());
    drop(local.hold(&p).await.unwrap());
    assert!(!local.stash(1, None).await.unwrap());
    assert_eq!(local.file_url(&p, false).await.unwrap(), None);
}

/// 本地那一份删掉之前叫一声（服务器在这时看编码）；这时有人拿着就先不删
#[tokio::test]
async fn before_evict_runs_while_the_file_is_still_there() {
    let (_f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, _) = asset(&core, "e.mp4", 50_000, 1);
    let saw = Arc::new(Mutex::new(None));
    let s2 = saw.clone();
    core.storage().on_before_evict(Arc::new(move |id, path| {
        let s2 = s2.clone();
        Box::pin(async move {
            *s2.lock().unwrap() = Some((id, path.is_file()));
        })
    }));
    core.stash(id, None).await.unwrap();
    assert_eq!(*saw.lock().unwrap(), Some((id, true)));
    assert!(!p.exists());
}

/// 经网关：请求不签名、这个进程里没有密钥；限时地址是网关给的相对地址，记一会儿不重复问
#[tokio::test]
async fn gateway_mode_signs_nothing_itself() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, true)).await;
    let (id, p, _, bytes) = asset(&core, "g.mp4", 6 << 20, 2);
    f.no_list_parts.store(true, Ordering::SeqCst);
    core.stash(id, None).await.unwrap();
    assert!(f.objects.lock().unwrap().get("files/Movies/g.mp4") == Some(&bytes));
    assert!(f.unsigned.load(Ordering::SeqCst) >= 4 && !p.exists());
    let info = core.storage().info().unwrap();
    assert!(info.gateway && info.url_origin.is_none());
    let u = core.file_url(&p, false).await.unwrap().unwrap();
    assert_eq!(u, "/r2/captae-test/files/Movies/g.mp4?exp=1&sig=fake");
    assert_eq!(core.file_url(&p, false).await.unwrap().unwrap(), u);
    assert_eq!(f.count("SIGN"), 1, "同一个地址记着，不重复问网关");
    assert!(core.file_url(&p, true).await.unwrap().unwrap().ends_with("&dl=1"));
    assert_eq!(f.count("SIGN"), 2);
}

/// 启动时和桶里实际有的对一遍：那边没了的去掉记录，本地多留的一份清掉，没传完的补传
#[tokio::test]
async fn reconcile_matches_the_library_with_the_bucket() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (gone, p_gone, _, _) = asset(&core, "gone.mp4", 10_000, 1);
    let (kept, p_kept, _, b_kept) = asset(&core, "kept.mp4", 10_000, 2);
    core.stash(gone, None).await.unwrap();
    core.stash(kept, None).await.unwrap();
    let (late, p_late, _, _) = asset(&core, "late.mp4", 10_000, 3);
    // 有人直接在桶里删了一个；另一个本地还留着一份（上次取回来以后进程被结束）
    f.objects.lock().unwrap().remove("files/Movies/gone.mp4");
    std::fs::write(&p_kept, &b_kept).unwrap();
    // 列不出来时什么都不动
    f.fail_next("LIST", 1);
    assert!(core.storage_reconcile().await.is_err());
    assert!(core.lib.get(gone).unwrap().unwrap().exists);

    assert_eq!(core.storage_reconcile().await.unwrap(), (1, 1));
    assert!(!core.lib.get(gone).unwrap().unwrap().exists, "桶里没了：素材显示成文件不见了");
    assert!(core.lib.get(kept).unwrap().unwrap().exists && !p_kept.exists());
    assert!(p_late.exists());
    assert_eq!(core.stash_pending().await, 1);
    assert!(!p_late.exists() && core.lib.get(late).unwrap().unwrap().exists);
    let _ = p_gone;

    // 整个后台那一圈：起起来以后自己补传
    let (again, p_again, _, _) = asset(&core, "again.mp4", 10_000, 4);
    let bg = core.storage_start().unwrap();
    for _ in 0..100 {
        if !p_again.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    bg.abort();
    assert!(!p_again.exists() && core.lib.get(again).unwrap().unwrap().exists);
}

/// 入库以后放到后台去传（转换、剪辑的产物、上传的文件）：进度走 task 事件
#[tokio::test]
async fn stash_later_reports_through_task_events() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let mut rx = core.subscribe();
    let (id, p, _, _) = asset(&core, "later.mp4", 400_000, 8);
    core.stash_later(id);
    let mut states = vec![];
    let done = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(crate::Event::Task { task }) = rx.recv().await {
                if task.kind == "store" {
                    assert_eq!(task.asset_id, Some(id));
                    states.push(task.st);
                    if task.st != "run" {
                        break;
                    }
                }
            }
        }
    })
    .await;
    assert!(done.is_ok() && states.last() == Some(&"ok"), "{states:?}");
    assert!(!p.exists() && f.objects.lock().unwrap().contains_key("files/Movies/later.mp4"));
}

/// 取新文件名：对象存储里已经有素材用着的名字也算「有人用」。
/// 原来只看盘上：文件传完本地那份就删了，同名的第二个文件会写到同一个路径，入库是更新原来那一行、再传是覆盖原来那个对象，
/// 第一条素材的内容和记录一起没了
#[tokio::test]
async fn names_in_the_bucket_count_as_taken() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, first) = asset(&core, "same.mp4", 50_000, 1);
    core.stash(id, None).await.unwrap();
    assert!(!p.exists() && core.stored(&p).is_some());
    assert!(crate::util::taken(&p), "盘上没有，但对象存储里有素材用着它");
    let p2 = crate::util::unique_path(p.clone());
    assert_eq!(p2, core.paths.movies.join("same (2).mp4"));
    // 第二个传上去以后，第三个接着往后排
    std::fs::write(&p2, b"second").unwrap();
    let id2 = core.lib.add(&NewAsset { kind: "video".into(), title: "same".into(), path: p2.clone(), format: "MP4".into(), size: 6, ..Default::default() }).unwrap();
    core.stash(id2, None).await.unwrap();
    assert_eq!(crate::util::unique_path(p.clone()), core.paths.movies.join("same (3).mp4"));
    assert_ne!(id, id2);
    assert_eq!(f.objects.lock().unwrap().get("files/Movies/same.mp4"), Some(&first), "第一条的内容还是它自己的");
    // 保存位置以外的、别的 Core 的目录：不归这里管
    assert!(!crate::util::taken(Path::new("/nonexistent/same.mp4")));

    // 下载工具自己定的名字落在别的素材用着的路径上（yt-dlp：它只看盘上有没有同名的）：入库前改名，原来那条不动
    std::fs::write(&p, b"another video with the same title").unwrap();
    let moved = core.settle_name(&p).await;
    assert_eq!(moved, core.paths.movies.join("same (3).mp4"));
    assert!(!p.exists() && moved.exists());
    assert_eq!(core.stored(&p).map(|s| s.size), Some(50_000));
    // 一样大的（同一个任务把同一个文件又下了一遍）不动
    std::fs::write(&p, &first).unwrap();
    assert_eq!(core.settle_name(&p).await, p);

    // 这个 Core 关了以后登记自己失效：不再去问一个已经没有的库
    drop(core);
    assert!(!crate::util::taken(&core_gone(dir.path())));
}

fn core_gone(dir: &Path) -> PathBuf {
    Paths::portable(dir).movies.join("never-there.mp4")
}

/// 传到一半被丢掉（任务被暂停、取消：那个 future 直接被丢）：「正在传」的计数要回来。
/// 原来是前后两行 fetch_add / fetch_sub，后一行走不到，服务器从此一直算「在忙」
#[tokio::test]
async fn a_dropped_upload_gives_the_busy_count_back() {
    let (f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, _) = asset(&core, "drop.mp4", 100_000, 5);
    // 第一次失败以后要等很久才再试：这时把它丢掉
    core.storage().set_retry(vec![Duration::from_secs(600)]);
    f.fail_next("PUT", usize::MAX);
    let c2 = core.clone();
    let t = tokio::spawn(async move { c2.stash(id, None).await });
    for _ in 0..200 {
        if core.storage().uploading() == 1 && f.count("PUT") >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(core.storage().uploading(), 1, "正在传（等着重试）");
    t.abort();
    let _ = t.await;
    assert_eq!(core.storage().uploading(), 0, "丢掉以后计数回来了");
    assert!(p.exists(), "本地那一份没动");
}

/// 文件还没传上去就有人在用（刚下完、刚上传完就点了导出）：传完以后本地那一份先不删，等用的人放手、放够久了再清。
/// 原来还没传上去的拿到的是空把手，一传完本地的就被删掉，做到一半的转换、导出找不到文件
#[tokio::test]
async fn a_file_in_use_survives_its_own_upload() {
    let (_f, url) = fake().await;
    let dir = tempfile::tempdir().unwrap();
    let core = server(dir.path(), cfg(&url, false)).await;
    let (id, p, _, bytes) = asset(&core, "busy.mp4", 80_000, 2);
    core.storage().set_keep(Duration::from_millis(60));
    let held = core.hold(&p).await.unwrap();
    assert!(core.stash(id, None).await.unwrap());
    assert!(core.stored(&p).is_some());
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "有人拿着：传完了本地那一份还在");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(core.storage_sweep().await, 0);
    assert!(p.exists());
    drop(held);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(core.storage_sweep().await, 1);
    assert!(!p.exists() && core.lib.get(id).unwrap().unwrap().exists);

    // 清理、对账只删和对象存储里那一份一样大的：同一个路径上另一份内容（还没传上去的）不删
    std::fs::write(&p, b"not the stored one").unwrap();
    assert_eq!(core.storage_reconcile().await.unwrap(), (0, 0));
    assert!(p.exists(), "大小对不上的不是「上次没来得及清的副本」");
}
