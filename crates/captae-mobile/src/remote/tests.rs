//! 遥控电脑的测试：在本机起一个电脑端的服务（只听 127.0.0.1、不广播 Bonjour），手机这边用 `RemoteHub` 去连。
//! 覆盖：扫码和 6 位数配对、令牌只经安全存储回调、离线队列（存盘、重连后自动发、改到手机）、撤销后的状态、
//! 合并视图、电脑素材库和存到手机。

use super::*;
use crate::{edl_cut_lines, edl_default, edl_keep_lines, edl_snap_start, frame_plan, InitOptions, MobileEdl, MobileLine, MobileSegment, Platform};
use captae_core::tools::InProcessRunner;
use captae_core::{Core, Options, Paths};
use captae_remote::server::{Opts, Remote};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};

const PHONE: &str = "测试手机";

/// 内存里的安全存储；`fail` 时写不进去
#[derive(Default)]
struct MemStore {
    map: Mutex<HashMap<String, String>>,
    fail: AtomicBool,
}

impl SecureStore for MemStore {
    fn read(&self, key: String) -> Option<String> {
        self.map.lock().unwrap().get(&key).cloned()
    }
    fn write(&self, key: String, value: String) -> bool {
        if self.fail.load(Ordering::SeqCst) {
            return false;
        }
        self.map.lock().unwrap().insert(key, value);
        true
    }
    fn delete(&self, key: String) {
        self.map.lock().unwrap().remove(&key);
    }
}

/// 把回调记成一行行文字
#[derive(Default)]
struct Log(Mutex<Vec<String>>);

impl Log {
    fn has(&self, prefix: &str) -> bool {
        self.0.lock().unwrap().iter().any(|l| l.starts_with(prefix))
    }
    fn push(&self, s: String) {
        self.0.lock().unwrap().push(s);
    }
}

impl RemoteListener for Log {
    fn on_job(&self, job: DeviceJob) {
        self.push(format!("job {} {:?} {:?}", job.job.id, job.job.state, job.from));
    }
    fn on_removed(&self, _device: String, id: u64) {
        self.push(format!("removed {id}"));
    }
    fn on_finished(&self, _device: String, id: u64, _title: String, asset_id: Option<i64>) {
        self.push(format!("finished {id} {asset_id:?}"));
    }
    fn on_library(&self, _device: String) {
        self.push("library".into());
    }
    fn on_resync(&self, _device: String) {
        self.push("resync".into());
    }
    fn on_device(&self, d: MobileDevice) {
        self.push(format!("device {:?}", d.status));
    }
    fn on_devices(&self) {
        self.push("devices".into());
    }
    fn on_pending(&self) {
        self.push("pending".into());
    }
    fn on_pending_sent(&self, task: PendingTask, job: DeviceJob) {
        self.push(format!("sent {} -> {} {:?}", task.url, job.job.id, job.from));
    }
    fn on_save(&self, s: SaveProgress) {
        self.push(format!("save {:?} {}/{}", s.state, s.got_bytes, s.total_bytes));
    }
    fn on_saves_restored(&self, saves: Vec<SaveProgress>) {
        self.push(format!("restored {:?}", saves.iter().map(|s| s.id).collect::<Vec<_>>()));
    }
}

/// 电脑那一头：自己的 Runtime、核心库（Rust 自己下直链，不用 aria2c）、远程服务
struct Desk {
    _dir: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    core: Core,
    remote: Remote,
}

impl Desk {
    fn new() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let core = {
            let _g = crate::tests::lang_lock();
            rt.block_on(Core::open_with(Options { paths: Paths::portable(dir.path()), sidecar_dir: None, restore: false }, Arc::new(InProcessRunner))).unwrap()
        };
        let remote = Remote::new(core.clone(), Opts { name: "测试电脑".into(), on_change: None, bind: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), bonjour: false });
        let st = rt.block_on(remote.set_enabled(true)).unwrap();
        assert!(st.running);
        Desk { _dir: dir, rt, core, remote }
    }
    fn qr(&self) -> String {
        self.remote.pairing(false).unwrap().uri
    }
    fn port(&self) -> u16 {
        self.remote.status().port.unwrap()
    }
    fn enable(&self, on: bool) {
        self.rt.block_on(self.remote.set_enabled(on)).unwrap();
    }
}

struct Phone {
    _dir: tempfile::TempDir,
    core: Arc<MobileCore>,
    secure: Arc<MemStore>,
    hub: Arc<RemoteHub>,
    log: Arc<Log>,
}

fn phone_with(platform: Platform) -> Phone {
    let dir = tempfile::tempdir().unwrap();
    let _g = crate::tests::lang_lock();
    let core = MobileCore::new(InitOptions {
        data_dir: dir.path().join("data").display().to_string(),
        downloads_dir: dir.path().join("dl").display().to_string(),
        platform,
        language: "zh-CN".into(),
        native_lib_dir: None,
    })
    .unwrap();
    let secure = Arc::new(MemStore::default());
    let hub = RemoteHub::new(core.clone(), opts(dir.path()), secure.clone()).unwrap();
    let log = Arc::new(Log::default());
    hub.set_listener(log.clone());
    Phone { _dir: dir, core, secure, hub, log }
}

fn opts(dir: &Path) -> RemoteOptions {
    RemoteOptions { phone_name: PHONE.into(), cache_dir: dir.join("cache").display().to_string() }
}

/// UniFFI 的 async 在 App 里由 Swift / Kotlin 驱动，不在 tokio 里；测试里也用一个不相干的小执行器
fn block<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(f)
}

fn wait(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < until {
        if ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("等了 {secs} 秒还没有：{what}");
}

/// 本机文件服务器：GET / HEAD 任何路径都回同一份数据（`n` 字节）
fn files(n: usize) -> (u16, Vec<u8>) {
    let data: Vec<u8> = (0..n).map(|i| (i * 7 % 251) as u8).collect();
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let body = data.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let body = body.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).starts_with("HEAD");
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                if !head {
                    let _ = s.write_all(&body);
                }
            });
        }
    });
    (port, data)
}

fn pair(p: &Phone, d: &Desk) -> MobileDevice {
    block(p.hub.pair_qr(d.qr())).unwrap()
}

fn online(p: &Phone, fp: &str) {
    wait("电脑在线", 20, || p.hub.status_of(fp) == Some(DeviceStatus::Online));
}

#[test]
fn pairing_keeps_token_in_secure_store() {
    let d = Desk::new();
    let p = phone_with(Platform::IosStore);

    // 不是 Captae 的二维码
    assert!(p.hub.parse_pair_link("https://example.com".into()).is_none());
    let e = block(p.hub.pair_qr("hello".into())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::BAD_LINK);

    let uri = d.qr();
    let info = p.hub.parse_pair_link(uri.clone()).unwrap();
    assert_eq!((info.name.as_str(), info.known), ("测试电脑", false));
    let dev = block(p.hub.pair_qr(uri.clone())).unwrap();
    assert_eq!(dev.id, info.fingerprint);
    assert_eq!((dev.name.as_str(), dev.status), ("测试电脑", DeviceStatus::Idle));
    assert!(p.log.has("devices"));
    // 同一个二维码再扫：用过一次就作废
    let e = block(p.hub.pair_qr(uri.clone())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::PAIR_CLOSED);
    assert!(p.hub.parse_pair_link(uri).unwrap().known);

    // 令牌只在安全存储里：256 位，computers.json 里没有
    let token = p.secure.read(store::token_key(&dev.id)).unwrap();
    assert_eq!(token.len(), 43);
    let file = std::fs::read_to_string(p.core.data_dir().join("remote/computers.json")).unwrap();
    assert!(file.contains(&dev.id) && !file.contains(&token), "{file}");
    // 电脑上记下了这台手机的名字
    assert_eq!(d.remote.status().devices[0].name, PHONE);

    // 连上
    p.hub.set_active(true);
    online(&p, &dev.id);
    assert!(p.log.has("device Online"));
    let devs = p.hub.devices();
    assert_eq!(devs.len(), 2);
    assert_eq!((devs[0].id.as_str(), devs[0].local, devs[0].name.as_str()), (LOCAL_DEVICE, true, PHONE));

    // 6 位数配对同一台：还是一台，令牌换了新的
    let code6 = d.remote.pairing(false).unwrap().code;
    let e = block(p.hub.pair_code("127.0.0.1".into(), d.port(), if code6 == "000000" { "111111".into() } else { "000000".into() })).unwrap_err();
    assert_eq!(convert::code_of(&e), code::PAIR_MISMATCH);
    let dev2 = block(p.hub.pair_code("127.0.0.1".into(), d.port(), code6)).unwrap();
    assert_eq!(dev2.id, dev.id);
    assert_eq!(p.hub.devices().len(), 2);
    assert_ne!(p.secure.read(store::token_key(&dev.id)).unwrap(), token);
    online(&p, &dev.id);

    // 改名只改手机这边
    let r = p.hub.rename(dev.id.clone(), " 书房的 Mac ".into()).unwrap();
    assert_eq!((r.name.as_str(), r.computer_name.as_str()), ("书房的 Mac", "测试电脑"));

    // 重新打开：令牌从安全存储读；安全存储空了（钥匙串被清）就要重新配对
    p.hub.set_active(false);
    let again = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
    assert_eq!(again.device(dev.id.clone()).unwrap().status, DeviceStatus::Idle);
    assert_eq!(again.device(dev.id.clone()).unwrap().name, "书房的 Mac");
    let empty = RemoteHub::new(p.core.clone(), opts(p._dir.path()), Arc::new(MemStore::default())).unwrap();
    assert_eq!(empty.device(dev.id.clone()).unwrap().status, DeviceStatus::NeedsPairing);
    let e = block(empty.send(dev.id.clone(), SendOptions { url: "https://example.com/a.mp4".into(), ..Default::default() })).unwrap_err();
    assert_eq!(convert::code_of(&e), code::NEEDS_PAIRING);

    // 安全存储写不进去：配对算失败，不留下没有令牌的电脑
    let p2 = phone_with(Platform::Android);
    p2.secure.fail.store(true, Ordering::SeqCst);
    let e = block(p2.hub.pair_qr(d.qr())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::NEEDS_PAIRING);
    assert_eq!(p2.hub.devices().len(), 1);

    // 删掉：令牌一起删
    p.hub.remove(dev.id.clone()).unwrap();
    assert!(p.secure.read(store::token_key(&dev.id)).is_none());
    assert_eq!(p.hub.devices().len(), 1);
}

#[test]
fn offline_queue_resends_after_reconnect() {
    let d = Desk::new();
    let (fport, data) = files(4 * 1024 * 1024);
    let p = phone_with(Platform::IosStore);
    let dev = pair(&p, &d);
    p.hub.set_active(true);
    online(&p, &dev.id);

    // 电脑关掉「让手机连接这台电脑」：手机看到离线
    d.enable(false);
    wait("电脑离线", 20, || p.hub.status_of(&dev.id) == Some(DeviceStatus::Offline));

    let url = format!("http://127.0.0.1:{fport}/queued.mp4");
    let r = block(p.hub.send(dev.id.clone(), SendOptions { url: url.clone(), title: Some("等电脑".into()), ..Default::default() })).unwrap();
    let SendResult::Queued { task } = r else { panic!("应该进队列") };
    assert_eq!((task.url.as_str(), task.title.as_deref(), task.can_run_here), (url.as_str(), Some("等电脑"), true));
    // 上架版不能在手机上下的网站也能排队，但改不到手机上
    let yt = block(p.hub.send(dev.id.clone(), SendOptions { url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into(), ..Default::default() })).unwrap();
    let SendResult::Queued { task: yt } = yt else { panic!() };
    assert!(!yt.can_run_here);
    // 坏链接不进队列
    let e = block(p.hub.send(dev.id.clone(), SendOptions { url: "ftp://x".into(), ..Default::default() })).unwrap_err();
    assert_eq!(convert::code_of(&e), code::BAD_REQUEST);
    assert_eq!(p.hub.pending().len(), 2);
    assert_eq!(p.hub.device(dev.id.clone()).unwrap().waiting, 2);
    assert!(p.log.has("pending"));
    // 存在数据目录里：重新打开还在
    let again = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
    assert_eq!(again.pending().len(), 2);
    drop(again);

    // 合并视图：电脑那组里有等它上线的任务
    let g = p.hub.merged_jobs(None, None);
    assert_eq!(g.len(), 2);
    assert_eq!((g[0].device.id.as_str(), g[0].pending.len()), (dev.id.as_str(), 2));
    assert_eq!(g[1].device.id, LOCAL_DEVICE);
    assert_eq!(p.hub.merged_jobs(None, Some("等电脑".into()))[0].pending.len(), 1);

    // YouTube 那条先删掉，剩下的等电脑上线自动发
    p.hub.remove_pending(yt.id).unwrap();
    d.enable(true);
    // App 发现到电脑（Bonjour 的 TXT 里有指纹）：马上再找，不等重连间隔
    let svc = DiscoveredService { name: "测试电脑".into(), hosts: vec!["127.0.0.1".into()], port: d.port(), txt: HashMap::from([("fp".to_string(), dev.id.clone()), ("v".into(), "1".into())]) };
    assert_eq!(p.hub.discovered(svc), Some(dev.id.clone()));
    online(&p, &dev.id);
    wait("队列发出去了", 20, || p.hub.pending().is_empty());
    wait("回调 on_pending_sent", 5, || p.log.has(&format!("sent {url}")));
    // 电脑上的任务记着是这台手机加的
    wait("电脑上有这个任务", 10, || d.core.jobs().iter().any(|j| j.url == url && j.from.as_deref() == Some(PHONE)));
    wait("手机缓存里有电脑上的任务", 10, || p.hub.remote_jobs(dev.id.clone()).iter().any(|j| j.url == url));
    let g = p.hub.merged_jobs(Some(dev.id.clone()), None);
    assert_eq!(g.len(), 1);
    assert!(g[0].jobs.windows(2).all(|w| w[0].job.id > w[1].job.id), "新的在前");
    assert!(g[0].jobs.iter().any(|j| j.job.url == url && j.from.as_deref() == Some(PHONE)));
    // 下完：电脑的素材库里有它，存到手机字节一样
    wait("电脑上下完", 30, || p.log.has("finished"));
    let secs = block(p.hub.merged_library(LibraryQuery::default(), None));
    assert_eq!(secs.len(), 2);
    assert_eq!(secs[0].device.id, dev.id);
    assert!(secs[0].error.is_none(), "{:?}", secs[0].error);
    let a = secs[0].items.iter().find(|a| a.asset.url == url).expect("电脑素材库里有它").asset.clone();
    assert!(a.path.is_empty(), "电脑上的路径不给手机");
    assert_eq!(block(p.hub.remote_asset(dev.id.clone(), a.id)).unwrap().unwrap().id, a.id);
    // 没有 ffmpeg，电脑上没有封面
    assert_eq!(block(p.hub.remote_thumbnail(dev.id.clone(), a.id, false)).unwrap(), None);
    let dest = p._dir.path().join("saved/queued.mp4");
    let s = p.hub.save_to_phone(dev.id.clone(), a.id, dest.display().to_string()).unwrap();
    wait("存到手机", 20, || p.hub.saves().iter().any(|x| x.id == s.id && x.state == SaveState::Done));
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    assert!(!dest.with_extension("mp4.etag").exists());
    // 存完自动进了这台手机的素材库，带着电脑素材库里的标题、来源
    let saved = p.hub.saves().into_iter().find(|x| x.id == s.id).unwrap();
    let local = p.core.asset(saved.local_asset_id.expect("存完要导入手机素材库")).unwrap().unwrap();
    assert_eq!((local.title.as_str(), local.url.as_str(), local.site.as_str(), local.bytes), (a.title.as_str(), a.url.as_str(), a.site.as_str(), data.len() as u64));
    assert_eq!(local.path, dest.display().to_string());
    // 存到一半马上暂停、马上继续，反复几次：续传的位置对，字节一样
    let dest2 = p._dir.path().join("saved/again.mp4");
    let s2 = p.hub.save_to_phone(dev.id.clone(), a.id, dest2.display().to_string()).unwrap();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(3));
        p.hub.pause_save(s2.id).unwrap();
        p.hub.resume_save(s2.id).unwrap();
    }
    wait("暂停继续以后存完", 20, || p.hub.saves().iter().any(|x| x.id == s2.id && x.state == SaveState::Done));
    assert_eq!(std::fs::read(&dest2).unwrap(), data);
    // 取消：删掉下了一半的文件
    let dest3 = p._dir.path().join("saved/cancel.mp4");
    let s3 = p.hub.save_to_phone(dev.id.clone(), a.id, dest3.display().to_string()).unwrap();
    let c = p.hub.cancel_save(s3.id).unwrap();
    assert!(matches!(c.state, SaveState::Cancelled | SaveState::Done));
    if c.state == SaveState::Cancelled {
        // 还在路上的写入落到删掉的那个文件上，路径上不会再冒出来
        std::thread::sleep(Duration::from_millis(200));
        assert!(!dest3.exists());
    }
    assert!(p.hub.saves().iter().all(|x| x.id != s3.id));

    // 再离线、再排一条，这次改成在手机上下（直链，上架版也行）
    d.enable(false);
    wait("电脑离线", 20, || p.hub.status_of(&dev.id) == Some(DeviceStatus::Offline));
    let url2 = format!("http://127.0.0.1:{fport}/phone.mp4");
    let SendResult::Queued { task: t2 } = block(p.hub.send(dev.id.clone(), SendOptions { url: url2.clone(), ..Default::default() })).unwrap() else { panic!() };
    let m = p.hub.move_to_phone(vec![]);
    assert_eq!((m.moved.len(), m.kept.len()), (1, 0));
    assert_eq!(m.moved[0].url, url2);
    assert!(p.hub.pending().iter().all(|x| x.id != t2.id));
    let local = p.hub.merged_jobs(Some(LOCAL_DEVICE.into()), None);
    assert!(local[0].jobs.iter().any(|j| j.job.url == url2 && j.device == LOCAL_DEVICE));
}

#[test]
fn revoked_computer_is_locked_out() {
    let d = Desk::new();
    let p = phone_with(Platform::Android);
    let dev = pair(&p, &d);
    p.hub.set_active(true);
    online(&p, &dev.id);
    wait("收到任务快照", 10, || p.log.has("resync"));

    let id = d.remote.status().devices[0].id.clone();
    d.remote.revoke(&id).unwrap();
    wait("手机看到被撤销", 20, || p.hub.status_of(&dev.id) == Some(DeviceStatus::Revoked));
    assert!(p.log.has("device Revoked"));
    // 令牌删掉了，computers.json 记着被撤销
    assert!(p.secure.read(store::token_key(&dev.id)).is_none());
    let file = std::fs::read_to_string(p.core.data_dir().join("remote/computers.json")).unwrap();
    assert!(file.contains("\"revoked\": true"), "{file}");
    // 再发任务、查素材库：直接拒绝，不进队列
    let e = block(p.hub.send(dev.id.clone(), SendOptions { url: "https://example.com/a.mp4".into(), ..Default::default() })).unwrap_err();
    assert_eq!((convert::code_of(&e), e.detail().action.as_str()), (code::UNAUTHORIZED, "pair"));
    assert!(p.hub.pending().is_empty());
    let e = block(p.hub.remote_library(dev.id.clone(), LibraryQuery::default())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::UNAUTHORIZED);
    let secs = block(p.hub.merged_library(LibraryQuery::default(), None));
    assert_eq!(secs[0].error.as_ref().map(|e| e.code.as_str()), Some(code::UNAUTHORIZED));
    // 重新打开还是被撤销；set_active 不会再去连
    let again = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
    assert_eq!(again.device(dev.id.clone()).unwrap().status, DeviceStatus::Revoked);
    again.set_active(true);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(again.device(dev.id.clone()).unwrap().status, DeviceStatus::Revoked);

    // 电脑上已经撤销、手机这边没发现（不在线时被撤销）：第一次调接口拿到 401 时记下
    let d2 = Desk::new();
    let p2 = phone_with(Platform::IosStore);
    let dev2 = pair(&p2, &d2);
    let id2 = d2.remote.status().devices[0].id.clone();
    d2.remote.revoke(&id2).unwrap();
    let e = block(p2.hub.refresh_remote_jobs(dev2.id.clone())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::UNAUTHORIZED);
    assert_eq!(p2.hub.status_of(&dev2.id), Some(DeviceStatus::Revoked));
    assert!(p2.secure.read(store::token_key(&dev2.id)).is_none());
}

#[test]
fn rejected_pending_task_is_not_resent() {
    let d = Desk::new();
    let p = phone_with(Platform::IosStore);
    let dev = pair(&p, &d);
    // 电脑只收 4096 个字以内的链接：手机这边看着是个链接，电脑会拒
    let long = format!("https://example.com/{}.mp4", "a".repeat(5000));
    // App 在后台（没 set_active）：发的任务进队列，不去连
    let SendResult::Queued { task } = block(p.hub.send(dev.id.clone(), SendOptions { url: long, ..Default::default() })).unwrap() else { panic!("后台时进队列") };
    assert_eq!(p.hub.status_of(&dev.id), Some(DeviceStatus::Idle));
    // 到前台：连上、发出去；电脑拒绝了就记下错误、留在队列里、不再自动发
    p.hub.set_active(true);
    online(&p, &dev.id);
    wait("记下电脑拒绝的原因", 20, || p.hub.pending().iter().any(|t| t.id == task.id && t.error.is_some()));
    let t = p.hub.pending().into_iter().find(|t| t.id == task.id).unwrap();
    assert_eq!(t.error.as_ref().unwrap().code, code::BAD_REQUEST);
    // 重连一次也不会再发
    p.hub.set_active(false);
    p.hub.set_active(true);
    online(&p, &dev.id);
    std::thread::sleep(Duration::from_millis(500));
    assert!(d.core.jobs().is_empty());
    // 重试：照样被拒；删掉
    p.hub.retry_pending(t.id).unwrap();
    wait("又被拒", 20, || p.hub.pending().iter().any(|x| x.id == t.id && x.error.is_some()));
    p.hub.remove_pending(t.id).unwrap();
    assert!(p.hub.pending().is_empty());
}

fn sha256(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(b))
}

/// 电脑上下一个 `n` 字节的文件、进素材库，返回素材 id 和原数据
fn desk_asset(p: &Phone, d: &Desk, dev: &str, n: usize) -> (i64, Vec<u8>) {
    let (fport, data) = files(n);
    let url = format!("http://127.0.0.1:{fport}/big.mp4");
    let SendResult::Sent { job } = block(p.hub.send(dev.to_string(), SendOptions { url, ..Default::default() })).unwrap() else { panic!("电脑在线时应该直接发") };
    wait("电脑上下完", 60, || d.core.job(job.id).is_some_and(|j| j.asset_id.is_some()));
    (d.core.job(job.id).unwrap().asset_id.unwrap(), data)
}

#[test]
fn save_resumes_after_reopen() {
    let d = Desk::new();
    let p = phone_with(Platform::IosStore);
    let dev = pair(&p, &d);
    p.hub.set_active(true);
    online(&p, &dev.id);
    let (asset, data) = desk_asset(&p, &d, &dev.id, 24 * 1024 * 1024);

    // App 存到一半被结束：丢掉 RemoteHub（后台任务一起停），saves.json 里还是「在下」。
    // 本机很快，可能来不及停在中间：换个文件名再来，最多 8 次
    let size = |f: &Path| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0);
    let mut hit = None;
    let mut hub = p.hub.clone();
    for k in 0..8 {
        let dest = p._dir.path().join(format!("saved/resume-{k}.mp4"));
        let s = hub.save_to_phone(dev.id.clone(), asset, dest.display().to_string()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while size(&dest) == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_micros(200));
        }
        drop(hub);
        std::thread::sleep(Duration::from_millis(300));
        let file = std::fs::read_to_string(p.core.data_dir().join("remote/saves.json")).unwrap();
        hub = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
        let got = size(&dest);
        if got > 0 && (got as usize) < data.len() {
            assert!(file.contains("\"running\""), "{file}");
            hit = Some((s.id, dest, got));
            break;
        }
    }
    let p_hub = hub;
    let (id, dest, got) = hit.expect("8 次都没停在中间");
    // 重开：找回这一条（进度按文件实际大小），到前台时发 on_saves_restored，电脑连上就接着下
    let r = p_hub.saves().into_iter().find(|x| x.id == id).unwrap();
    assert_eq!((r.state, r.got_bytes), (SaveState::Running, got));
    let log = Arc::new(Log::default());
    p_hub.set_listener(log.clone());
    p_hub.set_active(true);
    assert!(log.has(&format!("restored [{id}]")), "{:?}", log.0.lock().unwrap());
    wait("重开后接着存完", 30, || p_hub.saves().iter().any(|x| x.id == id && x.state == SaveState::Done));
    let out = std::fs::read(&dest).unwrap();
    assert_eq!(sha256(&out), sha256(&data), "续传后哈希一致");
    let done = p_hub.saves().into_iter().find(|x| x.id == id).unwrap();
    assert!(done.done_at.is_some());
    // 再重开：下完的记录还在（7 天内），不会再发 on_saves_restored
    let again = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
    let log2 = Arc::new(Log::default());
    again.set_listener(log2.clone());
    let kept = again.saves().into_iter().find(|x| x.id == id).unwrap();
    assert_eq!((kept.state, kept.got_bytes, kept.done_at), (SaveState::Done, data.len() as u64, done.done_at));
    again.set_active(true);
    assert!(!log2.has("restored"));
    again.set_active(false);
    p_hub.set_active(false);
}

#[test]
fn finished_saves_expire_after_seven_days() {
    let d = Desk::new();
    let p = phone_with(Platform::Android);
    let dev = pair(&p, &d);
    let day = 24 * 3600 * 1000;
    let rec = |id: u64, state: &str, done_at: Option<i64>, device: &str| store::SaveRec {
        id,
        device: device.into(),
        asset_id: id as i64,
        path: p._dir.path().join(format!("saved/{id}.mp4")).display().to_string(),
        got: 100,
        total: 100,
        state: state.into(),
        created_at: now_ms() - 9 * day,
        done_at,
        error_code: None,
        error_message: None,
        local_asset_id: None,
    };
    let st = store::Store::open(p.core.data_dir().join("remote")).unwrap();
    st.save_saves(
        &[
            rec(1, "done", Some(now_ms() - 8 * day), &dev.id),   // 下完 8 天：清掉
            rec(2, "done", Some(now_ms() - day), &dev.id),       // 下完 1 天：留着
            rec(3, "paused", None, &dev.id),                     // 没下完的不按时间清
            rec(4, "done", Some(now_ms() - day), "别的电脑"),     // 电脑已经删掉了：清掉
            rec(5, "failed", None, &dev.id),
        ],
        6,
    )
    .unwrap();
    let hub = RemoteHub::new(p.core.clone(), opts(p._dir.path()), p.secure.clone()).unwrap();
    let ids: Vec<u64> = hub.saves().iter().map(|s| s.id).collect();
    assert_eq!(ids, vec![2, 3, 5]);
    let s2 = hub.saves().into_iter().find(|s| s.id == 2).unwrap();
    assert_eq!((s2.state, s2.done_at.is_some()), (SaveState::Done, true));
    // 文件里也清掉了；新的编号接着排
    let (left, next) = st.saves();
    assert_eq!(left.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 3, 5]);
    assert_eq!(next, 6);
    // 暂停、失败的不算「找回」，到前台不自动下
    let log = Arc::new(Log::default());
    hub.set_listener(log.clone());
    hub.set_active(true);
    assert!(!log.has("restored"));
    // 忘掉一条：文件里也没了
    hub.forget_save(5);
    assert_eq!(st.saves().0.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 3]);
    // 删掉这台电脑：它的记录全清
    hub.remove(dev.id.clone()).unwrap();
    assert!(hub.saves().is_empty() && st.saves().0.is_empty());
}

// ------------------------------------------------------------------ 1.0 第 4 阶段：能力、分类、逐句字幕、剪辑、时间轴、导出、边下边播

/// 导出的回调记成一行行文字
#[derive(Default)]
struct EditLog(Mutex<Vec<RemoteExport>>, Mutex<u32>);

impl RemoteEditListener for EditLog {
    fn on_export(&self, e: RemoteExport) {
        self.0.lock().unwrap().push(e);
    }
    fn on_capabilities(&self, _device: String) {
        *self.1.lock().unwrap() += 1;
    }
}

fn have_ffmpeg() -> bool {
    let ok = |bin: &str| std::process::Command::new(bin).arg("-version").output().is_ok_and(|o| o.status.success());
    let both = ok("ffmpeg") && ok("ffprobe");
    if !both {
        eprintln!("没有 ffmpeg / ffprobe，跳过");
    }
    both
}

impl Desk {
    /// 带着这台电脑上的 ffmpeg 的电脑端（时间轴、导出要用），别的和 `Desk::new` 一样
    fn with_tools() -> Desk {
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let paths = Paths::portable(dir.path());
        paths.ensure().unwrap();
        std::fs::write(paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
        let core = {
            let _g = crate::tests::lang_lock();
            rt.block_on(Core::open(Options { paths, sidecar_dir: None, restore: false })).unwrap()
        };
        let remote = Remote::new(core.clone(), Opts { name: "测试电脑".into(), on_change: None, bind: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), bonjour: false });
        assert!(rt.block_on(remote.set_enabled(true)).unwrap().running);
        Desk { _dir: dir, rt, core, remote }
    }

    /// 20 秒的测试片（两秒一个关键帧，带声音）放进电脑的素材库，带三句字幕
    fn clip(&self, name: &str) -> i64 {
        let to = self.core.paths.movies.join(name);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        let st = std::process::Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=20", "-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "50", "-keyint_min", "50", "-sc_threshold", "0", "-c:a", "aac", "-shortest"])
            .arg(&to)
            .status()
            .unwrap();
        assert!(st.success());
        let id = self.rt.block_on(self.core.import_file(&to, None, None)).unwrap();
        let cue = |s: f64, e: f64, text: &str| captae_core::subtitle::Cue { start: s, end: e, text: text.into() };
        self.core.lib.set_cues(id, "zh", "file", &[cue(2.0, 4.0, "大家好，欢迎来到这一期"), cue(6.0, 9.0, "今天讲怎么下载视频"), cue(12.0, 15.0, "下载视频其实很简单")]).unwrap();
        id
    }
}

/// 1.0 的电脑端：能力问得到；分类、逐句字幕、搜台词、剪辑方案、时间轴、导出、能不能放、取一段数据都走得通；
/// 手机存的方案电脑上读到的是同一份；从电脑存到手机时逐句字幕跟着带过来
#[test]
fn edit_against_a_current_computer() {
    if !have_ffmpeg() {
        return;
    }
    let (d, p) = (Desk::with_tools(), phone_with(Platform::IosStore));
    let edits = Arc::new(EditLog::default());
    p.hub.set_edit_listener(edits.clone());
    let id = d.clip("片子.mp4");
    let cat = d.core.lib.add_category("教程", "讲怎么做的", "user").unwrap();
    d.core.lib.set_category(&[id], Some(cat), "user").unwrap();
    let dev = pair(&p, &d).id;
    // 还没连上、没问过：都答不会（界面先不出入口）
    assert!(!p.hub.has_capability(dev.clone(), Capability::Edl));
    p.hub.set_active(true);
    online(&p, &dev);
    wait("问到电脑会什么", 10, || p.hub.has_capability(dev.clone(), Capability::Edl));
    for c in [Capability::Categories, Capability::Cues, Capability::CuesSearch, Capability::Section, Capability::Timeline, Capability::Export, Capability::Playable] {
        assert!(p.hub.has_capability(dev.clone(), c), "{c:?}");
    }
    assert!(!p.hub.has_capability(dev.clone(), Capability::FramesSearch), "画面搜索的地址还没有，电脑不报");
    assert!(*edits.1.lock().unwrap() >= 1, "能力变了要回调");
    assert_eq!(p.hub.computer_version(dev.clone()), env!("CARGO_PKG_VERSION"));
    assert_eq!(convert::code_of(&block(p.hub.remote_frames_search(dev.clone(), "猫".into(), None)).unwrap_err()), code::TOO_OLD);
    // 记在 computers.json 里：重开、电脑离线时也答得出
    let file = std::fs::read_to_string(p.core.data_dir().join("remote/computers.json")).unwrap();
    assert!(file.contains("\"caps\"") && file.contains("timeline"), "{file}");

    // ---- 分类、按分类查
    let cats = block(p.hub.remote_categories(dev.clone())).unwrap();
    assert_eq!((cats.items.len(), cats.items[0].name.as_str(), cats.items[0].count, cats.uncategorized), (1, "教程", 1, 0));
    let q = |category| LibraryQuery { category, ..Default::default() };
    let page = block(p.hub.remote_library(dev.clone(), q(Some(cat)))).unwrap();
    assert_eq!((page.total, page.items[0].id, page.items[0].category_id), (1, id, Some(cat)));
    assert_eq!(block(p.hub.remote_library(dev.clone(), q(Some(0)))).unwrap().total, 0, "0 = 未分类");
    assert_eq!(block(p.hub.remote_library(dev.clone(), q(None))).unwrap().total, 1);

    // ---- 逐句字幕、搜台词
    let sheet = block(p.hub.remote_cues(dev.clone(), id, None)).unwrap();
    assert_eq!((sheet.lang.as_str(), sheet.cues.len(), sheet.cues[1].text.as_str(), sheet.cues[1].start), ("zh", 3, "今天讲怎么下载视频", 6.0));
    let found = block(p.hub.remote_cues_search(dev.clone(), "下载视频".into(), None, 0)).unwrap();
    assert_eq!((found.total, found.assets, found.groups[0].asset.id, found.groups[0].lines.len()), (2, 1, id, 2));
    assert!(found.groups[0].asset.path.is_empty(), "电脑上的路径不给手机");

    // ---- 剪辑方案：手机上按字幕删一句，存回电脑；电脑这头读到的是同一份
    let blank = block(p.hub.remote_edl_get(dev.clone(), id)).unwrap();
    assert_eq!(blank, edl_default());
    let lines: Vec<MobileLine> = sheet.cues.iter().map(|c| MobileLine { start: c.start, end: c.end }).collect();
    let cut = edl_cut_lines(20.0, blank, vec![6.0], lines);
    assert_eq!((cut.segments.len(), cut.cut.clone()), (2, vec![6.0]));
    let saved = block(p.hub.remote_edl_set(dev.clone(), id, cut.clone())).unwrap();
    assert_eq!(saved, cut);
    assert_eq!(MobileEdl::from(&captae_core::edl::get(&d.core, id).unwrap()), cut, "桌面端读到的是同一份");
    let bad = MobileEdl { segments: vec![MobileSegment { id: 1, start: 0.0, end: 99.0 }], cut: vec![], pad: 0.3 };
    assert_eq!(convert::code_of(&block(p.hub.remote_edl_set(dev.clone(), id, bad)).unwrap_err()), code::FAILED);

    // ---- 时间轴：关键帧、小图（有缓存、能取消）、波形
    let keys = block(p.hub.remote_keyframes(dev.clone(), id, None, None)).unwrap();
    assert_eq!((keys.total, keys.keys[1]), (10, 2.0));
    assert_eq!(edl_snap_start(keys.keys.clone(), 5.5), 4.0);
    let plan = frame_plan(0.0, 20.0, 10, 20.0);
    let gone = CancelToken::new();
    gone.cancel();
    assert_eq!(block(p.hub.remote_frame(dev.clone(), id, 1, plan.tier_ms, plan.slots[2].index, Some(gone))).unwrap(), None, "已经不要了的不取");
    let f = block(p.hub.remote_frame(dev.clone(), id, 1, plan.tier_ms, plan.slots[2].index, None)).unwrap().unwrap();
    let jpg = std::fs::read(&f).unwrap();
    assert!(f.contains("captae-remote-frames") && jpg[..2] == [0xFF, 0xD8]);
    assert_eq!(block(p.hub.remote_frame(dev.clone(), id, 1, plan.tier_ms, 99, None)).unwrap(), None, "片尾以后没有");
    let wave = block(p.hub.remote_waveform(dev.clone(), id, 24, Some(3.0), Some(9.0))).unwrap();
    assert_eq!(wave.len(), 24);

    // ---- 能不能放、取一段数据（边下边播走的就是它）
    let play = block(p.hub.remote_playable(dev.clone(), id)).unwrap();
    assert_eq!((play.mode, play.video.as_deref(), play.audio.as_deref()), (PlayMode::Direct, Some("h264"), Some("aac")));
    let whole = std::fs::read(d.core.paths.movies.join("片子.mp4")).unwrap();
    let chunk = block(p.hub.remote_media_range(dev.clone(), id, false, 100, 4096)).unwrap();
    assert_eq!((chunk.total, chunk.data.as_slice()), (whole.len() as u64, &whole[100..4196]));
    let tail = block(p.hub.remote_media_range(dev.clone(), id, false, whole.len() as u64 - 10, 4096)).unwrap();
    assert_eq!(tail.data.as_slice(), &whole[whole.len() - 10..]);
    assert_eq!(play.bytes, whole.len() as u64);

    // ---- 导出：电脑上做，进度和结果经回调来，电脑的素材库里多一条
    let before = d.core.lib.count().unwrap();
    let job = block(p.hub.remote_export(dev.clone(), id, true, true, None)).unwrap();
    assert_eq!((job.asset_id, job.device.as_str()), (Some(id), dev.as_str()));
    wait("导出做完", 30, || edits.0.lock().unwrap().iter().any(|e| e.id == job.id && e.state == ExportState::Done && !e.asset_ids.is_empty()));
    let done = p.hub.remote_exports(dev.clone()).into_iter().find(|e| e.id == job.id).unwrap();
    assert_eq!((done.state, done.files, done.asset_ids.len()), (ExportState::Done, Some(1), 1));
    assert_eq!(d.core.lib.count().unwrap(), before + 1);
    let made = block(p.hub.remote_asset(dev.clone(), done.asset_ids[0])).unwrap().unwrap();
    // 删了 6–9 秒那一句（前后各留 0.3）：留 0–6.3 和 8.7–20，无损从关键帧（0、8）开始，6.3 + 12 = 18.3 秒左右
    assert!(made.duration.is_some_and(|x| x > 17.9 && x < 19.4) && made.parent_id == Some(id), "{made:?}");
    assert!(!block(p.hub.remote_export_cancel(dev.clone(), job.id)).unwrap(), "做完了的取消不了");
    // 没有这一段：直接报错，不留任务
    assert_eq!(convert::code_of(&block(p.hub.remote_export(dev.clone(), id, true, true, Some(99))).unwrap_err()), code::FAILED);

    // ---- 只下一段：电脑上的任务带着这一段
    let sent = block(p.hub.send(dev.clone(), SendOptions { url: "http://127.0.0.1:9/movie.mp4".into(), section: Some(ClipRange { start: 90.0, end: Some(185.0) }), ..Default::default() })).unwrap();
    let SendResult::Sent { job: j } = sent else { panic!("电脑在线，应该直接发出去") };
    assert_eq!(d.core.job(j.id).unwrap().section.map(|s| (s.start, s.end)), Some((90.0, Some(185.0))));
    let e = block(p.hub.send(dev.clone(), SendOptions { url: "http://127.0.0.1:9/b.mp4".into(), section: Some(ClipRange { start: 90.0, end: Some(30.0) }), ..Default::default() })).unwrap_err();
    assert_eq!(convert::code_of(&e), code::BAD_REQUEST);

    // ---- 存到手机：逐句字幕跟着带过来，手机本地也能按句子剪、存自己的方案
    let out = p._dir.path().join("saved/片子.mp4");
    let s = p.hub.save_to_phone(dev.clone(), id, out.display().to_string()).unwrap();
    wait("存到手机", 20, || p.hub.saves().iter().any(|x| x.id == s.id && x.state == SaveState::Done && x.local_asset_id.is_some()));
    let local = p.hub.saves().into_iter().find(|x| x.id == s.id).unwrap().local_asset_id.unwrap();
    let mine = p.core.cues(local, None).unwrap();
    assert_eq!((mine.lang.as_str(), mine.cues.len()), ("zh", 3));
    assert_eq!(p.core.edl_get(local).unwrap(), edl_default());
    let kept = edl_keep_lines(20.0, edl_default(), vec![6.0], mine.cues.iter().map(|c| MobileLine { start: c.start, end: c.end }).collect());
    assert_eq!(p.core.edl_set(local, kept.clone()).unwrap(), kept);
    assert_eq!(p.core.edl_get(local).unwrap(), kept, "手机本地素材的方案存在手机自己的库里");
    assert_eq!(MobileEdl::from(&captae_core::edl::get(&d.core, id).unwrap()), cut, "不动电脑上的那一份");
}

/// 连的是 0.5.0 的电脑端（`/v1/info` 里没有 `caps`）：1.0 的每一条都不发请求、回 `too_old`；
/// 查素材库不带分类参数；带「只下一段」的任务不发。原来就有的（素材库、发任务、取文件）照常
#[test]
fn nothing_new_is_sent_to_an_old_computer() {
    let (d, p) = (Desk::new(), phone_with(Platform::IosStore));
    let (id, data) = {
        let dev = pair(&p, &d).id;
        p.hub.set_active(true);
        online(&p, &dev);
        desk_asset(&p, &d, &dev, 50_000)
    };
    let dev = p.hub.devices()[1].id.clone();
    wait("问过电脑会什么", 10, || p.hub.has_capability(dev.clone(), Capability::Edl));
    // 当成 0.5.0 回的：只有这四项，没有 caps
    p.hub.store_info(&dev, &serde_json::json!({"app": "captae", "v": 1, "version": "0.5.0", "name": "测试电脑"}));
    assert_eq!(p.hub.computer_version(dev.clone()), "0.5.0");
    for c in [Capability::Categories, Capability::Cues, Capability::CuesSearch, Capability::Section, Capability::Edl, Capability::Timeline, Capability::Export, Capability::Playable, Capability::FramesSearch] {
        assert!(!p.hub.has_capability(dev.clone(), c), "{c:?}");
    }
    // 这台测试电脑其实是 1.0 的，新地址它都会答：回 too_old 说明请求根本没发出去
    let old = |e: MobileError| assert_eq!(convert::code_of(&e), code::TOO_OLD, "{}", e.detail().message);
    old(block(p.hub.remote_categories(dev.clone())).unwrap_err());
    old(block(p.hub.remote_cues(dev.clone(), id, None)).unwrap_err());
    old(block(p.hub.remote_cues_search(dev.clone(), "下载".into(), None, 0)).unwrap_err());
    old(block(p.hub.remote_edl_get(dev.clone(), id)).unwrap_err());
    old(block(p.hub.remote_edl_set(dev.clone(), id, edl_default())).unwrap_err());
    old(block(p.hub.remote_keyframes(dev.clone(), id, None, None)).unwrap_err());
    old(block(p.hub.remote_frame(dev.clone(), id, 1, 2000, 0, None)).unwrap_err());
    old(block(p.hub.remote_waveform(dev.clone(), id, 0, None, None)).unwrap_err());
    old(block(p.hub.remote_export(dev.clone(), id, true, true, None)).unwrap_err());
    old(block(p.hub.remote_export_cancel(dev.clone(), 1)).unwrap_err());
    old(block(p.hub.remote_playable(dev.clone(), id)).unwrap_err());
    old(block(p.hub.remote_prepare(dev.clone(), id)).unwrap_err());
    old(block(p.hub.remote_media_range(dev.clone(), id, true, 0, 10)).unwrap_err());
    // 查素材库带了分类：这个参数不发过去（发了的话这台电脑会按分类筛、一条都没有）
    let cat = d.core.lib.add_category("空的分类", "", "user").unwrap();
    let page = block(p.hub.remote_library(dev.clone(), LibraryQuery { category: Some(cat), ..Default::default() })).unwrap();
    assert_eq!(page.total, 1, "分类参数没有发给不会分类的电脑");
    let all = block(p.hub.merged_library(LibraryQuery { category: Some(cat), ..Default::default() }, Some(dev.clone())));
    assert_eq!((all[0].total, all[0].error.is_none()), (1, true));
    // 只下一段：不发，电脑上一个任务都没多
    let jobs = d.core.jobs().len();
    old(block(p.hub.send(dev.clone(), SendOptions { url: "http://127.0.0.1:9/a.mp4".into(), section: Some(ClipRange { start: 5.0, end: None }), ..Default::default() })).unwrap_err());
    assert_eq!((d.core.jobs().len(), p.hub.pending().len()), (jobs, 0));
    // 原来就有的照常：发任务（不带新字段）、看素材、取原文件的一段
    let SendResult::Sent { .. } = block(p.hub.send(dev.clone(), SendOptions { url: "http://127.0.0.1:9/a.mp4".into(), ..Default::default() })).unwrap() else { panic!("应该直接发出去") };
    assert_eq!(block(p.hub.remote_asset(dev.clone(), id)).unwrap().unwrap().id, id);
    let chunk = block(p.hub.remote_media_range(dev.clone(), id, false, 10, 100)).unwrap();
    assert_eq!((chunk.total, chunk.data.as_slice()), (data.len() as u64, &data[10..110]));
    // 电脑离线时排着的「只下一段」：连上、发现电脑不认，记下原因、不发、也不挪到手机上下
    d.enable(false);
    wait("电脑离线", 20, || p.hub.devices()[1].status == DeviceStatus::Offline);
    p.hub.store_info(&dev, &serde_json::json!({"app": "captae", "v": 1, "version": "", "name": "测试电脑"}));
    let SendResult::Queued { task } = block(p.hub.send(dev.clone(), SendOptions { url: "http://127.0.0.1:9/c.mp4".into(), section: Some(ClipRange { start: 5.0, end: Some(9.0) }), ..Default::default() })).unwrap() else { panic!("离线应该排着") };
    assert_eq!((task.section, task.can_run_here), (Some(ClipRange { start: 5.0, end: Some(9.0) }), false));
    assert!(p.hub.move_to_phone(vec![]).moved.is_empty(), "只下一段的不挪到手机上");
    assert_eq!(p.hub.pending().len(), 1);
}

// ------------------------------------------------------------------ 自己部署的服务器（1.0 第 3 阶段）

/// 「服务器」那一头：寄在里面的那份白名单路由（`Remote::hosted`，和正式的服务器程序用的是同一份），
/// 加一个配对的地址和认令牌的一层，经 https 给出去（证书由测试现造的根证书签，手机这头另外信它）。
/// 正式的服务器程序怎么认人、怎么限速在 `crates/captae-server` 的测试里；这里测的是手机这头
struct Cloud {
    _dir: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    core: Core,
    st: Arc<CloudState>,
    https: Option<captae_remote::testing::TestHttps>,
}

struct CloudState {
    /// 现在显示的配对值
    code: Mutex<Option<String>>,
    /// 配对过的手机：令牌 → 设备编号
    phones: Mutex<HashMap<String, String>>,
    remote: Mutex<Option<Remote>>,
}

const CLOUD_ID: &str = "0123456789abcdef01234567";

impl Cloud {
    fn new() -> Cloud {
        use axum::extract::{Request, State};
        use axum::http::StatusCode;
        use axum::response::{IntoResponse, Response};
        use axum::Json;
        use captae_remote::server::{Hosted, Phone as Paired};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let core = {
            let _g = crate::tests::lang_lock();
            rt.block_on(Core::open_with(Options { paths: Paths::portable(dir.path()), sidecar_dir: None, restore: false }, Arc::new(InProcessRunner))).unwrap()
        };
        let st = Arc::new(CloudState { code: Mutex::new(None), phones: Mutex::new(HashMap::new()), remote: Mutex::new(None) });
        let s2 = st.clone();
        let remote = Remote::hosted(core.clone(), Hosted { name: "测试服务器".into(), on_change: None, has_device: Arc::new(move |id| s2.phones.lock().unwrap().values().any(|d| d == id)) });
        *st.remote.lock().unwrap() = Some(remote.clone());
        fn refuse(status: StatusCode, code: &str) -> Response {
            (status, Json(json!({"error": code, "code": code}))).into_response()
        }
        async fn pair(State(st): State<Arc<CloudState>>, Json(b): Json<Value>) -> Response {
            let right = st.code.lock().unwrap().take_if(|c| b["code"].as_str() == Some(c.as_str()));
            if right.is_none() {
                return refuse(StatusCode::CONFLICT, "PAIR_CLOSED");
            }
            let n = st.phones.lock().unwrap().len();
            let (token, device) = (format!("cpp_test_{n}"), format!("dev{n}"));
            st.phones.lock().unwrap().insert(token.clone(), device.clone());
            Json(json!({"token": token, "device": device, "name": "测试服务器", "id": CLOUD_ID})).into_response()
        }
        async fn auth(State(st): State<Arc<CloudState>>, mut req: Request, next: axum::middleware::Next) -> Response {
            let token = req.headers().get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or_default().to_string();
            let Some(id) = st.phones.lock().unwrap().get(&token).cloned() else { return refuse(StatusCode::UNAUTHORIZED, "UNAUTHORIZED") };
            req.extensions_mut().insert(Paired { id, name: PHONE.into() });
            next.run(req).await
        }
        let hosted = remote.hosted_router().layer(axum::middleware::from_fn_with_state(st.clone(), auth));
        let app = axum::Router::new().route("/v1/pair", axum::routing::post(pair)).with_state(st.clone()).merge(hosted);
        let https = rt.block_on(captae_remote::testing::https(app));
        Cloud { _dir: dir, rt, core, st, https: Some(https) }
    }

    fn origin(&self) -> String {
        self.https.as_ref().unwrap().origin.clone()
    }

    /// 网页上「设置 › 手机」出的二维码
    fn qr(&self) -> String {
        let code = captae_remote::proto::random_b64(16);
        *self.st.code.lock().unwrap() = Some(code.clone());
        let origin = self.origin();
        captae_remote::proto::ServerLink { name: captae_remote::proto::server_host(&origin), origin, code }.to_uri()
    }

    /// 在网页上断开这台手机
    fn revoke_all(&self) {
        self.st.phones.lock().unwrap().clear();
        self.st.remote.lock().unwrap().as_ref().unwrap().devices_changed();
    }

    fn add_asset(&self, title: &str) -> i64 {
        let p = self._dir.path().join(format!("{title}.mp4"));
        std::fs::write(&p, b"0123456789").unwrap();
        self.core.lib.add(&captae_core::library::NewAsset { kind: "video".into(), title: title.into(), path: p, format: "MP4".into(), size: 10, ..Default::default() }).unwrap()
    }
}

/// 扫服务器的二维码配对：和电脑并列在设备列表里，各看各的数据；令牌只在安全存储里；发任务、取文件、能力开关走的是同一份代码；
/// 再扫一次还是这一台；服务器上断开以后是「被断开」；服务器不在时任务排着等它
#[test]
fn a_server_pairs_by_qr_and_sits_next_to_the_computers() {
    let cloud = Cloud::new();
    let d = Desk::new();
    let p = phone_with(Platform::IosStore);
    p.hub.set_active(true);

    // ---- 扫码页认两种码
    let uri = cloud.qr();
    let host = cloud.origin().trim_start_matches("https://").to_string();
    let info = p.hub.parse_pair_link(uri.clone()).unwrap();
    assert!(info.server && !info.known && info.fingerprint.is_empty());
    assert_eq!((info.name.as_str(), info.hosts.clone(), info.port), (host.as_str(), vec!["localhost".to_string()], cloud.origin().rsplit(':').next().unwrap().parse::<u16>().unwrap()));
    let desk_info = p.hub.parse_pair_link(d.qr()).unwrap();
    assert!(!desk_info.server && !desk_info.fingerprint.is_empty());
    // 服务器只认 https 的地址；别的二维码都不是
    for bad in ["captae://server?u=http%3A%2F%2Fexample.com&c=x", "captae://server?c=x", "https://example.com", ""] {
        assert!(p.hub.parse_pair_link(bad.into()).is_none(), "{bad}");
    }
    let e = block(p.hub.pair_qr("captae://server?u=http%3A%2F%2Fexample.com&c=x".into())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::BAD_LINK);

    // ---- 配对：设备 id 是 srv-<服务器的编号>，令牌只在安全存储里
    let srv = block(p.hub.pair_qr(uri.clone())).unwrap();
    assert!(srv.server && !srv.local);
    assert_eq!((srv.id.as_str(), srv.name.as_str(), srv.hosts.clone()), (format!("srv-{CLOUD_ID}").as_str(), "测试服务器", vec!["localhost".to_string()]));
    assert_eq!(p.secure.read(store::token_key(&srv.id)).as_deref(), Some("cpp_test_0"));
    let file = std::fs::read_to_string(p.core.data_dir().join("remote/computers.json")).unwrap();
    assert!(file.contains("\"server\": true") && file.contains(&cloud.origin()) && !file.contains("cpp_test"), "{file}");
    online(&p, &srv.id);
    // 用过的二维码不能再用；说法是服务器的
    let e = block(p.hub.pair_qr(uri)).unwrap_err();
    assert_eq!(convert::code_of(&e), code::PAIR_CLOSED);
    assert!(e.detail().message.contains("服务器"), "{}", e.detail().message);

    // ---- 再配一台电脑：两台并列，各看各的
    let comp = pair(&p, &d);
    online(&p, &comp.id);
    let all = p.hub.devices();
    assert_eq!(all.iter().map(|x| (x.local, x.server)).collect::<Vec<_>>(), [(true, false), (false, true), (false, false)]);
    cloud.add_asset("服务器上的片子");
    let (_, _) = desk_asset(&p, &d, &comp.id, 2048);
    let on_server = block(p.hub.remote_library(srv.id.clone(), LibraryQuery::default())).unwrap();
    let on_desk = block(p.hub.remote_library(comp.id.clone(), LibraryQuery::default())).unwrap();
    assert_eq!(on_server.items.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(), ["服务器上的片子"]);
    assert_eq!((on_desk.total, on_desk.items[0].title.contains("服务器")), (1, false));
    assert!(on_server.items[0].path.is_empty());
    let merged = block(p.hub.merged_library(LibraryQuery::default(), None));
    assert_eq!(merged.iter().map(|s| (s.device.server, s.items.len(), s.error.is_none())).collect::<Vec<_>>(), [(true, 1, true), (false, 1, true), (false, 0, true)]);

    // ---- 能力、发任务（带只下一段）、取文件的一段：和连电脑是同一份代码
    wait("问到服务器会什么", 10, || p.hub.has_capability(srv.id.clone(), Capability::Section));
    assert!(p.hub.has_capability(srv.id.clone(), Capability::Playable) && !p.hub.has_capability(srv.id.clone(), Capability::FramesSearch));
    assert_eq!(p.hub.computer_version(srv.id.clone()), env!("CARGO_PKG_VERSION"));
    let (fport, _) = files(1024);
    let opts = SendOptions { url: format!("http://127.0.0.1:{fport}/clip.mp4"), section: Some(ClipRange { start: 10.0, end: Some(25.0) }), ..Default::default() };
    let SendResult::Sent { job } = block(p.hub.send(srv.id.clone(), opts.clone())).unwrap() else { panic!("服务器在线时应该直接发") };
    let j = cloud.core.job(job.id).unwrap();
    assert_eq!((j.req.origin.as_deref(), j.req.section.as_ref().map(|s| (s.start, s.end))), (Some("remote:测试手机"), Some((10.0, Some(25.0)))));
    assert!(d.core.jobs().iter().all(|x| x.req.section.is_none()), "发给服务器的任务没有跑到电脑上去");
    wait("服务器上的任务推到了手机", 10, || p.hub.remote_jobs(srv.id.clone()).iter().any(|x| x.id == job.id));
    assert!(p.hub.remote_jobs(comp.id.clone()).iter().all(|x| x.url != opts.url));
    let aid = on_server.items[0].id;
    let chunk = block(p.hub.remote_media_range(srv.id.clone(), aid, false, 2, 4)).unwrap();
    assert_eq!((chunk.data.as_slice(), chunk.total), (&b"2345"[..], 10));

    // ---- 同一台再扫一次：还是这一台（known），令牌换新的
    let uri2 = cloud.qr();
    assert!(p.hub.parse_pair_link(uri2.clone()).unwrap().known);
    let again = block(p.hub.pair_qr(uri2)).unwrap();
    assert_eq!(again.id, srv.id);
    assert_eq!(p.hub.devices().len(), 3);
    assert_eq!(p.secure.read(store::token_key(&srv.id)).as_deref(), Some("cpp_test_1"));
    online(&p, &srv.id);

    // ---- 重新打开 App：还是服务器，连得上
    let reopened = RemoteHub::new(p.core.clone(), opts_of(&p), p.secure.clone()).unwrap();
    let dev = reopened.device(srv.id.clone()).unwrap();
    assert!(dev.server && dev.status == DeviceStatus::Idle);
    drop(reopened);

    // ---- 在服务器的网页上断开：手机这头是「被断开」，令牌删掉；电脑不受影响；说法是服务器的
    cloud.revoke_all();
    wait("手机看到被断开", 20, || p.hub.status_of(&srv.id) == Some(DeviceStatus::Revoked));
    assert!(p.secure.read(store::token_key(&srv.id)).is_none());
    assert_eq!(p.hub.status_of(&comp.id), Some(DeviceStatus::Online));
    let e = block(p.hub.remote_library(srv.id.clone(), LibraryQuery::default())).unwrap_err();
    assert_eq!((convert::code_of(&e), e.detail().action.as_str()), (code::UNAUTHORIZED, "pair"));
    assert!(e.detail().message.contains("服务器") && !e.detail().message.contains("电脑"), "{}", e.detail().message);

    // ---- 重新配对以后服务器不在了：是「离线」，发的任务排着等它；说法里没有「同一个 Wi-Fi」
    let back = block(p.hub.pair_qr(cloud.qr())).unwrap();
    online(&p, &back.id);
    let mut cloud = cloud;
    // 停掉监听，再把已经连着的实时事件断开（停监听只是不收新连接，升级过的长连接不归它管；真的服务器停了连接也就断了）
    cloud.https.take();
    cloud.st.remote.lock().unwrap().as_ref().unwrap().drop_connections();
    wait("手机看到服务器离线", 30, || p.hub.status_of(&back.id) == Some(DeviceStatus::Offline));
    let r = block(p.hub.send(back.id.clone(), SendOptions { url: "https://example.com/later.mp4".into(), ..Default::default() })).unwrap();
    assert!(matches!(r, SendResult::Queued { .. }));
    assert_eq!(p.hub.device(back.id.clone()).unwrap().waiting, 1);
    let e = block(p.hub.remote_library(back.id.clone(), LibraryQuery::default())).unwrap_err();
    assert_eq!(convert::code_of(&e), code::UNREACHABLE);
    assert!(e.detail().message.contains("服务器") && !e.detail().message.contains("Wi-Fi"), "{}", e.detail().message);
    // 删掉这台服务器：等它的任务一起去掉
    p.hub.remove(back.id.clone()).unwrap();
    assert!(p.hub.pending().is_empty() && p.hub.devices().len() == 2);
    cloud.rt.block_on(async {});
}

fn opts_of(p: &Phone) -> RemoteOptions {
    opts(p._dir.path())
}
