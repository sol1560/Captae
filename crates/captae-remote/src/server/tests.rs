//! 远程控制的单元测试：服务只听 127.0.0.1、不广播 Bonjour，用本 crate 的客户端去连。
//! 覆盖：二维码配对和用一次作废、配对码过期、6 位数错 5 次作废、撤销后被拒、白名单外的请求全被拒、Range 下载、事件推送、
//! 1.0 加的只读接口（分类、逐句字幕、搜台词）。

use super::*;
use crate::client::{self, error_code, pair_code, pair_qr, Client, Credentials, RemoteEvent};
use crate::proto::{AddJob, LibQuery, PairLink, PhoneHello};
use captae_core::{Options, Paths};
use serde_json::{json, Value};
use std::time::Duration;

struct T {
    _dir: tempfile::TempDir,
    core: Core,
    remote: Remote,
}

async fn setup() -> T {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(Options { paths: Paths::portable(dir.path()), sidecar_dir: None, restore: false }).await.unwrap();
    let remote = Remote::new(core.clone(), Opts { name: "测试电脑".into(), on_change: None, bind: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), bonjour: false });
    let st = remote.set_enabled(true).await.unwrap();
    assert!(st.enabled && st.running);
    assert_eq!(st.hosts, vec!["127.0.0.1".to_string()]);
    T { _dir: dir, core, remote }
}

fn phone() -> PhoneHello {
    PhoneHello { name: "iPhone".into(), platform: "ios".into() }
}

async fn paired(t: &T) -> (Credentials, Arc<Client>) {
    let link = PairLink::parse(&t.remote.pairing(false).unwrap().uri).unwrap();
    let creds = pair_qr(&link, &phone()).await.unwrap();
    let c = Arc::new(Client::connect(creds.clone()).await.unwrap());
    (creds, c)
}

#[tokio::test]
async fn qr_pairing_is_one_time_and_revoke_locks_out() {
    let t = setup().await;
    let view = t.remote.pairing(false).unwrap();
    let link = PairLink::parse(&view.uri).unwrap();
    assert_eq!(link.fp, t.remote.fingerprint().unwrap());
    assert_eq!(link.name, "测试电脑");
    let creds = pair_qr(&link, &phone()).await.unwrap();
    assert_eq!(creds.name, "测试电脑");
    assert_eq!(creds.token.len(), 43, "256 位令牌");
    // 同一个二维码再扫一次：作废了
    let e = pair_qr(&link, &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::PAIR_CLOSED));

    // 电脑上只存哈希，文件 0600
    let dir = t.core.paths.data.join("remote");
    let state = std::fs::read_to_string(dir.join("state.json")).unwrap();
    assert!(!state.contains(&creds.token) && state.contains(&proto::token_hash(&creds.token)));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in ["state.json", "key.der", "cert.der"] {
            assert_eq!(std::fs::metadata(dir.join(f)).unwrap().permissions().mode() & 0o777, 0o600, "{f}");
        }
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }

    let c = Client::connect(creds.clone()).await.unwrap();
    assert_eq!(c.me().await.unwrap()["computer"], "测试电脑");
    let st = t.remote.status();
    assert_eq!(st.devices.len(), 1);
    assert_eq!((st.devices[0].name.as_str(), st.devices[0].platform.as_str()), ("iPhone", "ios"));

    // 撤销：马上被拒
    t.remote.revoke(&creds.device).unwrap();
    let e = c.me().await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::UNAUTHORIZED));
    let e = c.jobs().await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::UNAUTHORIZED));
    assert!(t.remote.status().devices.is_empty());
    assert_eq!(captae_core::errors::code_in(&t.remote.revoke(&creds.device).unwrap_err()), Some(code::NOT_FOUND));

    // 别的指纹（不是这台电脑）：连不上，报证书不对
    let mut fake = creds.clone();
    fake.fp = proto::fingerprint(b"another computer");
    let e = Client::connect(fake).await.err().unwrap();
    assert_eq!(error_code(&e), Some(client::code::CERT_MISMATCH));
}

#[tokio::test]
async fn pairing_codes_expire() {
    let t = setup().await;
    let view = t.remote.pairing(false).unwrap();
    let link = PairLink::parse(&view.uri).unwrap();
    // 5 分钟有效
    let ttl = view.expires_at - now_ms();
    assert!(ttl > proto::PAIR_TTL_MS - 5_000 && ttl <= proto::PAIR_TTL_MS);
    t.remote.0.pairing.lock().unwrap().as_mut().unwrap().expires = now_ms() - 1;
    let e = pair_qr(&link, &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::PAIR_EXPIRED));
    let e = pair_code("127.0.0.1", link.port, &view.code, &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::PAIR_EXPIRED));
    // 过期了再要：自动换一轮新的
    let v2 = t.remote.pairing(false).unwrap();
    assert_ne!(v2.uri, view.uri);
    assert!(v2.expires_at > now_ms());
    // 关掉「让手机连接」：配对码全部作废，也要不到新的
    t.remote.set_enabled(false).await.unwrap();
    assert_eq!(captae_core::errors::code_in(&t.remote.pairing(false).unwrap_err()), Some(code::PAIR_CLOSED));
    let e = pair_qr(&PairLink::parse(&v2.uri).unwrap(), &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(client::code::UNREACHABLE));
}

#[tokio::test]
async fn six_digits_void_after_five_wrong() {
    let t = setup().await;
    let view = t.remote.pairing(false).unwrap();
    let port = t.remote.status().port.unwrap();
    let wrong = if view.code == "000000" { "111111" } else { "000000" };
    for k in 1..=5 {
        let e = pair_code("127.0.0.1", port, wrong, &phone()).await.unwrap_err();
        assert_eq!(error_code(&e), Some(client::code::PAIR_MISMATCH), "第 {k} 次");
        assert_eq!(t.remote.pairing(false).unwrap().left, 5 - k);
    }
    // 第 6 次：就算对了也不行
    let e = pair_code("127.0.0.1", port, &view.code, &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::PAIR_VOID));
    let v = t.remote.pairing(false).unwrap();
    assert!(v.void && v.left == 0 && v.code == view.code, "作废以后不自动换（免得一直猜）");
    // 换一轮新的，对的 6 位数：配上，拿到的指纹就是这台电脑的
    let v = t.remote.pairing(true).unwrap();
    assert!(!v.void);
    let creds = pair_code("127.0.0.1", port, &v.code, &PhoneHello { name: "Pixel 9".into(), platform: "android".into() }).await.unwrap();
    assert_eq!(creds.fp, t.remote.fingerprint().unwrap());
    let c = Client::connect(creds).await.unwrap();
    assert_eq!(c.me().await.unwrap()["name"], "Pixel 9");
    // 用过了，整轮作废
    let e = pair_code("127.0.0.1", port, &v.code, &phone()).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::PAIR_CLOSED));
}

#[tokio::test]
async fn only_whitelisted_requests() {
    let t = setup().await;
    let (creds, _c) = paired(&t).await;
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(10))).unwrap();
    let base = proto::base_url("127.0.0.1", creds.port);
    let tok = creds.token.clone();
    use reqwest::Method;
    // 白名单外：改设置、AI 助手、cookies、删素材、插件那套接口、本机控制接口的路由……一律 403
    let forbidden: &[(Method, &str)] = &[
        (Method::GET, "/"),
        (Method::GET, "/v1/settings"),
        (Method::POST, "/v1/settings"),
        (Method::PATCH, "/v1/settings"),
        (Method::POST, "/v1/call"),
        (Method::GET, "/v1/cookies"),
        (Method::GET, "/v1/logins"),
        (Method::POST, "/v1/share"),
        (Method::POST, "/v1/sniffed"),
        (Method::POST, "/v1/focus"),
        (Method::POST, "/v1/check"),
        (Method::GET, "/v1/agent"),
        (Method::DELETE, "/v1/library/1"),
        (Method::POST, "/v1/library/1"),
        (Method::DELETE, "/v1/library/1/file"),
        (Method::PUT, "/v1/library/1/file"),
        (Method::DELETE, "/v1/jobs"),
        (Method::PUT, "/v1/jobs"),
        (Method::DELETE, "/v1/jobs/1"),
        (Method::GET, "/v1/jobs/1/wait"),
        (Method::POST, "/v1/tasks/1/cancel"),
        (Method::GET, "/v1/presets"),
        (Method::GET, "/v1/../v1/settings"),
    ];
    for (m, p) in forbidden {
        let r = http.request(m.clone(), format!("{base}{p}")).bearer_auth(&tok).body("{}").header("content-type", "application/json").send().await.unwrap();
        assert_eq!(r.status().as_u16(), 403, "{m} {p}");
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["code"], code::NOT_ALLOWED, "{m} {p}");
    }
    // 加任务带了不许带的字段（保存位置、yt-dlp / ffmpeg 参数、来源、请求头、cookies）：整个拒掉，一个任务都不加
    for extra in [
        json!({"output_dir": "/tmp"}),
        json!({"raw_args": ["--exec", "touch /tmp/x"]}),
        json!({"ytdlp_args": ["-o", "/tmp/x"]}),
        json!({"ffmpeg_args": ["-y"]}),
        json!({"origin": "ui"}),
        json!({"headers": {"Cookie": "a=b"}}),
        json!({"cookies": [{"name": "a", "value": "b"}]}),
        json!({"threads": 16}),
        json!({"record_live": true}),
    ] {
        let mut body = json!({"url": "https://example.com/a.mp4"});
        body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let r = http.post(format!("{base}/v1/jobs")).bearer_auth(&tok).json(&body).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 400, "{body}");
        assert_eq!(r.json::<Value>().await.unwrap()["code"], code::BAD_REQUEST);
    }
    // 只有 http / https 链接
    for u in ["file:///etc/passwd", "ftp://x/a.mp4", "javascript:alert(1)", ""] {
        let r = http.post(format!("{base}/v1/jobs")).bearer_auth(&tok).json(&json!({"url": u})).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 400, "{u}");
    }
    assert!(t.core.jobs().is_empty());
    // 动作也只认 JobAction 那几个
    let r = http.post(format!("{base}/v1/jobs/1/action")).bearer_auth(&tok).json(&json!({"action": "delete_files"})).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 400);
    // 没带令牌、令牌不对、令牌对但用在别处：401
    for (p, auth) in [("/v1/jobs", None), ("/v1/jobs", Some("x".repeat(43))), ("/v1/library", Some(String::new())), ("/v1/events", None), ("/v1/library/1/file", None)] {
        let mut rq = http.get(format!("{base}{p}"));
        if let Some(a) = auth {
            rq = rq.bearer_auth(a);
        }
        let r = rq.send().await.unwrap();
        assert_eq!(r.status().as_u16(), 401, "{p}");
    }
    // 不用令牌的只有这几个
    let r = http.get(format!("{base}/v1/info")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.json::<Value>().await.unwrap().get("fp").is_none());
}

#[tokio::test]
async fn range_download() {
    let t = setup().await;
    let (_, c) = paired(&t).await;
    // 放一个已知内容的文件进素材库
    let src = t.core.paths.movies.join("片段 1.mp4");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&src, &data).unwrap();
    let id = t
        .core
        .lib
        .add(&captae_core::library::NewAsset { kind: "video".into(), title: "片段 1".into(), path: src.clone(), format: "MP4".into(), size: data.len() as u64, ..Default::default() })
        .unwrap();
    let lib = c.library(&LibQuery::default()).await.unwrap();
    assert_eq!(lib["total"], 1);
    let item = &lib["items"][0];
    assert_eq!(item["title"], "片段 1");
    assert!(item.get("path").is_none(), "不给电脑上的路径");
    assert_eq!(item["hasThumb"], false);
    assert_eq!(error_code(&c.thumb(id).await.unwrap_err()), Some(code::NOT_FOUND));
    assert_eq!(error_code(&c.asset(id + 99).await.unwrap_err()), Some(code::NOT_FOUND));

    // 一段
    let (b, total) = c.file_range(id, 10, 19).await.unwrap();
    assert_eq!((b.as_slice(), total), (&data[10..20], data.len() as u64));
    let (b, _) = c.file_range(id, 299_990, 400_000).await.unwrap();
    assert_eq!(b.as_slice(), &data[299_990..]);
    // 超出范围：416
    let e = c.file_range(id, 300_000, 300_010).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::RANGE));

    // 整个下载，再从一半接着下
    let out = t._dir.path().join("phone.mp4");
    let n = c.download_to(id, &out, |_, _| {}).await.unwrap();
    assert_eq!((n, std::fs::read(&out).unwrap()), (data.len() as u64, data.clone()));
    // 模拟下到一半断了：留前 100000 字节和 etag
    let tls = client::tls(Some(&c.credentials().fp));
    let http = client::http_client(&tls, None).unwrap();
    let r = http.head(format!("{}/v1/library/{id}/file", proto::base_url("127.0.0.1", c.credentials().port))).bearer_auth(&c.credentials().token).send().await.unwrap();
    assert_eq!(r.headers()["accept-ranges"], "bytes");
    let etag = r.headers()["etag"].to_str().unwrap().to_string();
    std::fs::write(&out, &data[..100_000]).unwrap();
    std::fs::write(t._dir.path().join("phone.mp4.etag"), &etag).unwrap();
    let mut first = None;
    let n = c
        .download_to(id, &out, |got, _| {
            first.get_or_insert(got);
        })
        .await
        .unwrap();
    assert_eq!(first, Some(100_000), "从断的地方接着下");
    assert_eq!((n, std::fs::read(&out).unwrap()), (data.len() as u64, data.clone()));
    // 电脑上的文件换过了（etag 不一样）：从头下
    std::fs::write(&out, b"stale").unwrap();
    std::fs::write(t._dir.path().join("phone.mp4.etag"), "\"old\"").unwrap();
    c.download_to(id, &out, |_, _| {}).await.unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), data);
}

/// 1.0 加的三个只读接口（分类、某条素材的逐句字幕、搜台词）和 `/v1/library` 的 `category` 参数。旧客户端不带新参数时和原来一样
#[tokio::test]
async fn categories_and_cues_are_read_only() {
    let t = setup().await;
    let (creds, c) = paired(&t).await;
    let lib = &t.core.lib;
    let dir = t.core.paths.movies.clone();
    std::fs::create_dir_all(&dir).unwrap();
    let add = |title: &str, kind: &str| {
        let p = dir.join(format!("{title}.mp4"));
        std::fs::write(&p, b"x").unwrap();
        lib.add(&captae_core::library::NewAsset { kind: kind.into(), title: title.into(), path: p, format: "MP4".into(), size: 1, ..Default::default() }).unwrap()
    };
    let (a, b, pod) = (add("怎么下载视频", "video"), add("没归类的", "video"), add("一期播客", "audio"));
    let cat = lib.add_category("教程", "讲怎么做的", "user").unwrap();
    lib.set_category(&[a], Some(cat), "user").unwrap();
    let cue = |s: f64, text: &str| captae_core::subtitle::Cue { start: s, end: s + 2.0, text: text.into() };
    lib.set_cues(a, "zh", "site", &[cue(0.0, "大家好，欢迎来到这一期"), cue(2.0, "今天讲怎么下载视频"), cue(4.0, "下载视频其实很简单")]).unwrap();
    lib.set_cues(a, "en", "translate", &[cue(0.0, "Hello and welcome")]).unwrap();
    lib.set_cues(pod, "zh", "whisper", &[cue(10.0, "这期播客聊聊下载视频的工具")]).unwrap();

    // 分类
    let cats = c.categories().await.unwrap();
    assert_eq!((cats["items"].as_array().unwrap().len(), cats["items"][0]["id"].as_i64(), cats["items"][0]["name"].as_str(), cats["none"].as_u64()), (1, Some(cat), Some("教程"), Some(2)), "{cats}");

    // 素材库按分类筛；0 = 未分类；不带这个参数和原来一样
    let q = |category: Option<i64>| LibQuery { category, ..Default::default() };
    let all = c.library(&q(None)).await.unwrap();
    assert_eq!(all["total"], 3);
    let in_cat = c.library(&q(Some(cat))).await.unwrap();
    assert_eq!((in_cat["total"].as_u64(), in_cat["items"][0]["id"].as_i64()), (Some(1), Some(a)));
    assert!(in_cat["items"][0].get("path").is_none());
    let none = c.library(&q(Some(0))).await.unwrap();
    let mut ids: Vec<i64> = none["items"].as_array().unwrap().iter().map(|x| x["id"].as_i64().unwrap()).collect();
    ids.sort_unstable();
    assert_eq!(ids, [b, pod]);
    assert_eq!(c.library(&q(Some(9999))).await.unwrap()["total"], 0);

    // 逐句字幕：不说语言是原文那一份
    let v = c.cues(a, None).await.unwrap();
    assert_eq!((v["lang"].as_str(), v["cues"].as_array().unwrap().len(), v["cues"][1].clone()), (Some("zh"), 3, json!({"start": 2.0, "end": 4.0, "text": "今天讲怎么下载视频"})), "{v}");
    let mut langs: Vec<String> = serde_json::from_value(v["langs"].clone()).unwrap();
    langs.sort();
    assert_eq!(langs, ["en", "zh"]);
    let v = c.cues(a, Some("en")).await.unwrap();
    assert_eq!((v["lang"].as_str(), v["cues"][0]["text"].as_str()), (Some("en"), Some("Hello and welcome")));
    // 没有逐句字幕的素材：空的；没有这条素材：404
    assert_eq!(c.cues(b, None).await.unwrap()["cues"], json!([]));
    assert_eq!(error_code(&c.cues(9999, None).await.unwrap_err()), Some(code::NOT_FOUND));

    // 搜台词：两条素材、三句；每个素材给前 per 句；素材里没有电脑上的路径
    let v = c.cues_search("下载视频", None, None).await.unwrap();
    assert_eq!((v["total"].as_u64(), v["assets"].as_u64(), v["groups"].as_array().unwrap().len()), (Some(3), Some(2), 2), "{v}");
    for g in v["groups"].as_array().unwrap() {
        assert!(g["asset"].get("path").is_none() && g["asset"]["hasThumb"] == false && g["asset"]["title"].is_string(), "{g}");
        assert!(g["lines"].as_array().unwrap().iter().all(|l| l["text"].as_str().unwrap().contains("下载视频")));
    }
    let v = c.cues_search("下载视频", Some("video"), Some(1)).await.unwrap();
    assert_eq!((v["assets"].as_u64(), v["groups"][0]["asset"]["id"].as_i64(), v["groups"][0]["lines"].as_array().unwrap().len(), v["groups"][0]["more"].as_u64()), (Some(1), Some(a), 1, Some(1)), "{v}");
    assert_eq!(c.cues_search("没有人说过这句话", None, None).await.unwrap()["total"], 0);

    // 参数不对、带了不认的参数：400；这三个都只读，别的方法 403
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(10))).unwrap();
    let base = proto::base_url("127.0.0.1", creds.port);
    for p in ["/v1/cues", "/v1/cues?id=abc", "/v1/cues?id=1&path=/etc/passwd", "/v1/cues/search", "/v1/cues/search?q=", "/v1/cues/search?q=x&limit=9", "/v1/library?category=abc", "/v1/library?cat=1"] {
        let r = http.get(format!("{base}{p}")).bearer_auth(&creds.token).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 400, "{p}");
        assert_eq!(r.json::<Value>().await.unwrap()["code"], code::BAD_REQUEST, "{p}");
    }
    use reqwest::Method;
    for (m, p) in [(Method::POST, "/v1/categories"), (Method::DELETE, "/v1/categories"), (Method::PUT, "/v1/categories/1"), (Method::POST, "/v1/cues"), (Method::DELETE, "/v1/cues"), (Method::POST, "/v1/cues/search")] {
        let r = http.request(m.clone(), format!("{base}{p}")).bearer_auth(&creds.token).body("{}").header("content-type", "application/json").send().await.unwrap();
        assert_eq!(r.status().as_u16(), 403, "{m} {p}");
    }
    // 没带令牌：401
    for p in ["/v1/categories", "/v1/cues?id=1", "/v1/cues/search?q=x"] {
        assert_eq!(http.get(format!("{base}{p}")).send().await.unwrap().status().as_u16(), 401, "{p}");
    }
    // 什么都没改
    assert_eq!((lib.categories().unwrap().0.len(), lib.count().unwrap()), (1, 3));
}

/// 等下一条满足条件的事件（最多 10 秒）
async fn next_where(s: &mut client::Subscription, f: impl Fn(&RemoteEvent) -> bool) -> RemoteEvent {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let e = s.recv().await.expect("订阅断了");
            if f(&e) {
                return e;
            }
        }
    })
    .await
    .expect("10 秒内没等到")
}

#[tokio::test]
async fn events_are_pushed() {
    let t = setup().await;
    let (creds, c) = paired(&t).await;
    let mut sub = c.subscribe();
    assert_eq!(next_where(&mut sub, |_| true).await, RemoteEvent::Connected);
    assert_eq!(next_where(&mut sub, |_| true).await, RemoteEvent::Jobs(vec![]));
    assert!(t.remote.status().devices[0].online);
    // 手机加任务：桌面端记来源「iPhone」，推回来的任务也带着；任务记录写「来自 iPhone」
    let j = c.add(&AddJob { url: "http://127.0.0.1:9/movie.mp4".into(), ..Default::default() }).await.unwrap();
    assert_eq!(j["from"], "iPhone");
    let id = j["id"].as_u64().unwrap();
    let core_job = t.core.job(id).unwrap();
    assert_eq!(core_job.from.as_deref(), Some("iPhone"));
    assert!(core_job.log.iter().any(|l| l.1.contains("iPhone")));
    let ev = next_where(&mut sub, |e| matches!(e, RemoteEvent::Job(v) if v["id"] == id)).await;
    let RemoteEvent::Job(v) = ev else { unreachable!() };
    assert_eq!(v["from"], "iPhone");
    assert!(v.get("path").is_none());
    // 任务列表、取消
    assert!(c.jobs().await.unwrap().iter().any(|x| x["id"] == id));
    c.action(id, "cancel").await.unwrap();
    assert_eq!(next_where(&mut sub, |e| matches!(e, RemoteEvent::JobRemoved(_))).await, RemoteEvent::JobRemoved(id));
    assert_eq!(error_code(&c.action(id, "pause").await.unwrap_err()), Some(code::NOT_FOUND));
    // 素材库变了
    t.core.emit_library();
    assert_eq!(next_where(&mut sub, |e| matches!(e, RemoteEvent::Library)).await, RemoteEvent::Library);
    // 撤销：推送那条连接马上断开，客户端不再重连
    t.remote.revoke(&creds.device).unwrap();
    assert_eq!(next_where(&mut sub, |e| !matches!(e, RemoteEvent::Job(_) | RemoteEvent::JobRemoved(_))).await, RemoteEvent::Revoked);
    assert!(tokio::time::timeout(Duration::from_secs(3), sub.recv()).await.unwrap().is_none());
}

#[test]
fn ranges() {
    use super::routes::parse_range;
    assert_eq!(parse_range("bytes=0-9", 100), Some(Ok((0, 9))));
    assert_eq!(parse_range("bytes=90-", 100), Some(Ok((90, 99))));
    assert_eq!(parse_range("bytes=-10", 100), Some(Ok((90, 99))));
    assert_eq!(parse_range("bytes=50-500", 100), Some(Ok((50, 99))));
    assert_eq!(parse_range("bytes=100-", 100), Some(Err(())));
    assert_eq!(parse_range("bytes=5-1", 100), Some(Err(())));
    assert_eq!(parse_range("bytes=0-1,5-6", 100), None);
    assert_eq!(parse_range("items=0-1", 100), None);
}

#[test]
fn names_are_cleaned() {
    assert_eq!(clean_name("  iPhone\n\u{7}  ").as_deref(), Some("iPhone"));
    assert_eq!(clean_name("   "), None);
    assert_eq!(clean_name(&"长".repeat(80)).unwrap().chars().count(), 40);
}

// ------------------------------------------------------------------ 1.0 第 4 阶段：能力、只下一段、剪辑、时间轴、导出、能不能放

/// 手机搜画面的地址（`GET /v1/frames/search`）：配对过能调、撤销后被拒、不带令牌 401、回去的东西里没有电脑上的路径。
/// 这里没有模型，所以结果是空的、`status` 说明为什么（没开 `vision` 特性编的时候是 `unusable`，开了是 `no_model`）
#[tokio::test]
async fn frames_search_for_the_phone() {
    let t = setup().await;
    let (creds, c) = paired(&t).await;
    let v = c.frames_search("有猫的镜头", Some("video")).await.unwrap();
    assert_eq!((v["total"].as_u64(), v["groups"].as_array().map(Vec::len)), (Some(0), Some(0)), "{v}");
    assert!(matches!(v["status"].as_str(), Some("no_model" | "unusable")), "{v}");
    assert!(!v.to_string().contains(&t._dir.path().display().to_string()), "{v}");
    assert_eq!(error_code(&c.frames_search("  ", None).await.unwrap_err()), Some(code::BAD_REQUEST));
    // 不带令牌
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(10))).unwrap();
    let r = http.get(format!("{}/v1/frames/search?q=cat", proto::base_url("127.0.0.1", creds.port))).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    // 撤销以后
    t.remote.revoke(&creds.device).unwrap();
    assert_eq!(error_code(&c.frames_search("cat", None).await.unwrap_err()), Some(code::UNAUTHORIZED));
}

/// `/v1/info` 说这台电脑会什么；不用令牌，里面没有指纹和路径
#[tokio::test]
async fn info_reports_caps() {
    let t = setup().await;
    let (creds, c) = paired(&t).await;
    let caps = c.caps().await.unwrap();
    for want in [proto::cap::CATEGORIES, proto::cap::CUES, proto::cap::CUES_SEARCH, proto::cap::SECTION, proto::cap::EDL, proto::cap::TIMELINE, proto::cap::EXPORT, proto::cap::PLAYABLE] {
        assert!(caps.iter().any(|x| x == want), "少了 {want}：{caps:?}");
    }
    // 画面搜索只在这台电脑现在搜得了时才报：这里没有模型，不报
    assert!(!caps.iter().any(|x| x == proto::cap::FRAMES_SEARCH));
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(10))).unwrap();
    let v: Value = http.get(format!("{}/v1/info", proto::base_url("127.0.0.1", creds.port))).send().await.unwrap().json().await.unwrap();
    assert_eq!((v["app"].as_str(), v["v"].as_u64()), (Some("captae"), Some(1)));
    assert!(v.get("fp").is_none() && !v.to_string().contains(&t._dir.path().display().to_string()));
}

/// 加任务带「只下一段」：任务上记着这一段；时间段不对的整个拒掉；不带的和原来一样。段里多了不认的字段也拒
#[tokio::test]
async fn add_job_with_section() {
    let t = setup().await;
    let (creds, c) = paired(&t).await;
    let sec = |start, end| Some(proto::ClipSection { start, end, precise: false });
    let j = c.add(&AddJob { url: "http://127.0.0.1:9/movie.mp4".into(), section: sec(90.0, Some(185.0)), ..Default::default() }).await.unwrap();
    assert_eq!((j["section"]["start"].as_f64(), j["section"]["end"].as_f64()), (Some(90.0), Some(185.0)), "{j}");
    assert!(j["fmt"].as_str().unwrap().contains("1:30"), "{j}");
    assert!(j.get("path").is_none());
    let core_job = t.core.job(j["id"].as_u64().unwrap()).unwrap();
    assert_eq!(core_job.section.map(|s| (s.start, s.end)), Some((90.0, Some(185.0))));
    for bad in [sec(90.0, Some(30.0)), sec(0.0, None), sec(-1.0, Some(5.0))] {
        let e = c.add(&AddJob { url: "http://127.0.0.1:9/b.mp4".into(), section: bad, ..Default::default() }).await.unwrap_err();
        assert_eq!(error_code(&e), Some(code::BAD_REQUEST));
    }
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(10))).unwrap();
    let base = proto::base_url("127.0.0.1", creds.port);
    for body in [json!({"url": "http://127.0.0.1:9/c.mp4", "section": {"start": 1, "end": 5, "output": "/tmp/x"}}), json!({"url": "http://127.0.0.1:9/c.mp4", "section": "1:00-2:00"})] {
        let r = http.post(format!("{base}/v1/jobs")).bearer_auth(&creds.token).json(&body).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 400, "{body}");
    }
    assert_eq!(t.core.jobs().len(), 1);
    // 不带这一项：序列化出来没有这个字段（0.5.0 的电脑端不认它）
    assert!(serde_json::to_value(AddJob { url: "https://example.com/a".into(), ..Default::default() }).unwrap().get("section").is_none());
}

fn have_ffmpeg() -> bool {
    let ok = |bin: &str| std::process::Command::new(bin).arg("-version").output().is_ok_and(|o| o.status.success());
    let both = ok("ffmpeg") && ok("ffprobe");
    if !both {
        eprintln!("没有 ffmpeg / ffprobe，跳过");
    }
    both
}

/// 20 秒的测试片：320×180、25 帧、两秒一个关键帧，带一条正弦声音
fn make_clip(to: &std::path::Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    let st = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=20", "-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "50", "-keyint_min", "50", "-sc_threshold", "0", "-c:a", "aac", "-shortest"])
        .arg(to)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg 没生成测试片");
}

/// 一次请求：状态码、错误代码（回的是 JSON 时）、回应的原文
async fn raw(http: &reqwest::Client, m: reqwest::Method, url: String, token: Option<&str>, body: Option<Value>) -> (u16, String) {
    let mut rq = http.request(m, url);
    if let Some(t) = token {
        rq = rq.bearer_auth(t);
    }
    if let Some(b) = body {
        rq = rq.json(&b);
    }
    let r = rq.send().await.unwrap();
    let st = r.status().as_u16();
    (st, String::from_utf8_lossy(&r.bytes().await.unwrap()).to_string())
}

/// 给手机放开的剪辑那几条：配对过能调；没带令牌、撤销以后都被拒；回去的东西里没有电脑上的路径。
/// 手机存的剪辑方案和桌面端读到的是同一份；导出在电脑上做，结果进电脑的素材库
#[tokio::test]
async fn edit_routes_for_paired_phones() {
    if !have_ffmpeg() {
        return;
    }
    let t = setup().await;
    std::fs::write(t.core.paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    let (creds, c) = paired(&t).await;
    let src = t.core.paths.movies.join("片子.mp4");
    make_clip(&src);
    let id = t.core.import_file(&src, None, None).await.unwrap();
    let gone = t.core.paths.movies.join("没了.mp4");
    std::fs::write(&gone, b"x").unwrap();
    let gone_id = t.core.lib.add(&captae_core::library::NewAsset { kind: "video".into(), title: "没了".into(), path: gone.clone(), duration: Some(9.0), ..Default::default() }).unwrap();
    std::fs::remove_file(&gone).unwrap();
    let tls = client::tls(Some(&creds.fp));
    let http = client::http_client(&tls, Some(Duration::from_secs(30))).unwrap();
    let base = proto::base_url("127.0.0.1", creds.port);
    let tok = creds.token.clone();
    let root = t._dir.path().display().to_string();
    // 回去的每一份原文都收着，最后一起查有没有电脑上的路径
    let mut seen: Vec<String> = vec![];
    use reqwest::Method;

    // ---- 剪辑方案：没存过是默认的；存了再读是同一份；桌面端这头读到的也是它
    assert_eq!(c.edl_get(id).await.unwrap(), json!({"v": 1, "segments": [], "cut": [], "pad": 0.3}));
    let plan = json!({"segments": [{"id": 1, "start": 1.3, "end": 3.0}, {"id": 2, "start": 5.5, "end": 8.2}, {"id": 3, "start": 12.1, "end": 14.0}], "cut": [9.0], "pad": 0.5});
    let saved = c.edl_set(id, &plan).await.unwrap();
    assert_eq!((saved["v"].as_u64(), saved["segments"].as_array().unwrap().len(), saved["pad"].as_f64()), (Some(1), 3, Some(0.5)));
    assert_eq!(c.edl_get(id).await.unwrap(), saved);
    assert_eq!(serde_json::to_value(captae_core::ops::edit::edl_get(&t.core, id).unwrap()).unwrap(), saved, "桌面端读到的是同一份");
    // 不合规的存不进去，原来的还在
    let e = c.edl_set(id, &json!({"segments": [{"id": 1, "start": 0, "end": 99}]})).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::FAILED));
    assert_eq!(c.edl_get(id).await.unwrap(), saved);
    assert_eq!(error_code(&c.edl_get(9999).await.unwrap_err()), Some(code::NOT_FOUND));
    assert_eq!(error_code(&c.edl_set(9999, &plan).await.unwrap_err()), Some(code::NOT_FOUND));
    seen.push(saved.to_string());

    // ---- 关键帧、小图、波形
    let k = c.keyframes(id, None, None).await.unwrap();
    assert_eq!((k["total"].as_u64(), k["keys"][1].as_f64()), (Some(10), Some(2.0)), "{k}");
    assert_eq!(c.keyframes(id, Some(5.0), Some(7.0)).await.unwrap()["keys"], json!([4.0, 6.0, 8.0]));
    seen.push(k.to_string());
    let jpg = c.frame(id, 2000, 3).await.unwrap();
    assert!(jpg.len() > 200 && jpg[..2] == [0xFF, 0xD8], "不是 JPEG：{} 字节", jpg.len());
    assert_eq!(c.frame(id, 2000, 3).await.unwrap(), jpg, "取过的直接用");
    assert_ne!(c.frame(id, 2000, 7).await.unwrap(), jpg);
    assert_eq!(error_code(&c.frame(id, 2000, 10).await.unwrap_err()), Some(code::NOT_FOUND), "片尾以后没有");
    assert_eq!(error_code(&c.frame(id, 1234, 0).await.unwrap_err()), Some(code::BAD_REQUEST), "不是哪一级");
    let w = c.waveform(id, Some(20), Some(3.0), Some(6.0)).await.unwrap();
    assert_eq!(w.len(), 20);
    assert!(w.iter().all(|x| *x > 0.3), "{w:?}");
    assert_eq!(c.waveform(id, Some(16), None, None).await.unwrap().len(), 16);

    // ---- 能不能放：MP4 里的 H.264 加 AAC 直接能放，不用换封装
    let p = c.playable(id).await.unwrap();
    assert_eq!((p["play"].as_str(), p["video"].as_str(), p["audio"].as_str()), (Some("direct"), Some("h264"), Some("aac")), "{p}");
    seen.push(p.to_string());
    assert_eq!(error_code(&c.prepare(id).await.unwrap_err()), Some(code::FAILED));
    assert_eq!(error_code(&c.stream_range(id, 0, 9).await.unwrap_err()), Some(code::NOT_FOUND));

    // ---- 文件不在了：回「找不到」，说明里没有路径
    for path in ["keyframes", "frame?tier=2000&idx=0", "waveform?from=0&to=3", "playable", "stream"] {
        let (st, body) = raw(&http, Method::GET, format!("{base}/v1/library/{gone_id}/{path}"), Some(&tok), None).await;
        assert_eq!(st, 404, "{path}：{body}");
        seen.push(body);
    }
    let (st, body) = raw(&http, Method::POST, format!("{base}/v1/exports"), Some(&tok), Some(json!({"id": gone_id}))).await;
    assert_eq!(st, 404, "{body}");
    seen.push(body);

    // ---- 导出：电脑上做，是一个看得到进度的任务，结果进电脑的素材库
    let mut sub = c.subscribe();
    assert_eq!(next_where(&mut sub, |_| true).await, RemoteEvent::Connected);
    let before = t.core.lib.count().unwrap();
    let task = c.export(&proto::ExportReq { id, lossless: true, join: true, only: None }).await.unwrap();
    let tid = task["id"].as_u64().unwrap();
    assert_eq!((task["assetId"].as_i64(), task["st"].as_str().is_some()), (Some(id), true), "{task}");
    seen.push(task.to_string());
    // 做完：先是任务结束，再是带着新素材编号的那一条
    let done = next_where(&mut sub, |e| matches!(e, RemoteEvent::Export(v) if v["id"] == tid && v["assetIds"].is_array())).await;
    let RemoteEvent::Export(done) = done else { unreachable!() };
    assert_eq!((done["st"].as_str(), done["files"].as_u64(), done["assetIds"].as_array().map(Vec::len)), (Some("ok"), Some(1), Some(1)), "{done}");
    let secs = done["secs"].as_f64().unwrap();
    assert!((secs - 9.2).abs() < 0.25, "无损拼成一条：{secs} 秒，应该是 9.2 左右（起点吸到关键帧 0、4、12）");
    seen.push(done.to_string());
    assert_eq!(t.core.lib.count().unwrap(), before + 1, "电脑的素材库里多一条");
    let new_id = done["assetIds"][0].as_i64().unwrap();
    let made = c.asset(new_id).await.unwrap();
    assert!(made.get("path").is_none() && made["durS"].as_f64().is_some_and(|d| d > 9.0 && d < 10.6), "{made}");
    assert_eq!(t.core.lib.get(new_id).unwrap().unwrap().parent_id, Some(id), "挂在原素材下面");
    let list = c.exports().await.unwrap();
    assert_eq!((list.len(), list[0]["id"].as_u64(), list[0]["st"].as_str()), (1, Some(tid), Some("ok")), "{list:?}");
    seen.push(Value::Array(list).to_string());
    // 只导出一段、各自导出也行；没有的那一段、没标过段的素材：直接说原因，不留一个空任务
    let one = c.export(&proto::ExportReq { id, lossless: false, join: false, only: Some(2) }).await.unwrap();
    let one_id = one["id"].as_u64().unwrap();
    next_where(&mut sub, |e| matches!(e, RemoteEvent::Export(v) if v["id"] == one_id && v["assetIds"].is_array())).await;
    let e = c.export(&proto::ExportReq { id, lossless: true, join: true, only: Some(99) }).await.unwrap_err();
    assert_eq!(error_code(&e), Some(code::FAILED));
    assert_eq!(c.exports().await.unwrap().len(), 2, "没开始的不算");
    // 手机取消不了不是手机发起的任务，也看不到
    let c2 = t.core.clone();
    let other = t.core.new_task_id();
    let run = tokio::spawn(async move { c2.run_task_as(other, "export", "电脑上自己点的".into(), Some(id), |_| async { tokio::time::sleep(Duration::from_secs(20)).await; Ok(json!({})) }).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(error_code(&c.export_cancel(other).await.unwrap_err()), Some(code::NOT_FOUND));
    assert!(t.core.task(other).is_some_and(|x| x.st == "run"));
    assert!(c.exports().await.unwrap().iter().all(|x| x["id"] != other));
    assert!(t.core.cancel_task(other));
    let _ = run.await;
    assert!(!c.export_cancel(tid).await.unwrap(), "已经结束的取消不了");

    // ---- 白名单：这几条地址别的方法、别的写法照样 403；参数不对、带了不认的参数 400
    for (m, p) in [
        (Method::DELETE, format!("/v1/library/{id}/edl")),
        (Method::POST, format!("/v1/library/{id}/edl")),
        (Method::POST, format!("/v1/library/{id}/frame")),
        (Method::PUT, format!("/v1/library/{id}/stream")),
        (Method::GET, format!("/v1/library/{id}/prepare")),
        (Method::DELETE, "/v1/exports".to_string()),
        (Method::GET, format!("/v1/exports/{tid}")),
        (Method::GET, format!("/v1/exports/{tid}/cancel")),
        (Method::GET, format!("/v1/library/{id}/frames")),
        (Method::POST, "/v1/tasks/1/cancel".to_string()),
    ] {
        let (st, body) = raw(&http, m.clone(), format!("{base}{p}"), Some(&tok), Some(json!({}))).await;
        assert_eq!(st, 403, "{m} {p}：{body}");
    }
    for p in [format!("/v1/library/{id}/keyframes?from=abc"), format!("/v1/library/{id}/keyframes?path=/etc/passwd"), format!("/v1/library/{id}/frame"), format!("/v1/library/{id}/frame?tier=2000&idx=1&lane=x"), format!("/v1/library/{id}/waveform?n=abc")] {
        let (st, body) = raw(&http, Method::GET, format!("{base}{p}"), Some(&tok), None).await;
        assert_eq!(st, 400, "{p}：{body}");
    }
    for body in [json!({}), json!({"id": id, "out": "/tmp/x"}), json!({"id": id, "opts": {"lossless": true}})] {
        let (st, text) = raw(&http, Method::POST, format!("{base}/v1/exports"), Some(&tok), Some(body.clone())).await;
        assert_eq!(st, 400, "{body}：{text}");
    }

    // ---- 回去的东西里没有电脑上的路径
    for s in &seen {
        assert!(!s.contains(&root) && !s.contains("Movies") && !s.contains("thumbs"), "带出了电脑上的路径：{s}");
    }

    // ---- 没带令牌、令牌不对：401；撤销以后：401
    let all: Vec<(Method, String, Option<Value>)> = vec![
        (Method::GET, format!("/v1/library/{id}/edl"), None),
        (Method::PUT, format!("/v1/library/{id}/edl"), Some(plan.clone())),
        (Method::GET, format!("/v1/library/{id}/keyframes"), None),
        (Method::GET, format!("/v1/library/{id}/frame?tier=2000&idx=3"), None),
        (Method::GET, format!("/v1/library/{id}/waveform"), None),
        (Method::GET, format!("/v1/library/{id}/playable"), None),
        (Method::POST, format!("/v1/library/{id}/prepare"), None),
        (Method::GET, format!("/v1/library/{id}/stream"), None),
        (Method::GET, "/v1/exports".to_string(), None),
        (Method::POST, "/v1/exports".to_string(), Some(json!({"id": id}))),
        (Method::POST, format!("/v1/exports/{tid}/cancel"), None),
    ];
    for (m, p, body) in &all {
        for auth in [None, Some("x".repeat(43))] {
            let (st, text) = raw(&http, m.clone(), format!("{base}{p}"), auth.as_deref(), body.clone()).await;
            assert_eq!(st, 401, "没配对：{m} {p}：{text}");
        }
    }
    let count = t.core.lib.count().unwrap();
    t.remote.revoke(&creds.device).unwrap();
    for (m, p, body) in &all {
        let (st, text) = raw(&http, m.clone(), format!("{base}{p}"), Some(&tok), body.clone()).await;
        assert_eq!(st, 401, "撤销以后：{m} {p}：{text}");
        assert!(text.contains(code::UNAUTHORIZED));
    }
    assert_eq!(error_code(&c.edl_set(id, &json!({"segments": []})).await.unwrap_err()), Some(code::UNAUTHORIZED));
    assert_eq!(serde_json::to_value(captae_core::ops::edit::edl_get(&t.core, id).unwrap()).unwrap(), saved, "撤销以后改不了方案");
    assert_eq!(t.core.lib.count().unwrap(), count, "撤销以后导不出东西");
}

/// 导出到一半从手机取消：任务变成已取消，电脑上不留文件，素材库里不多东西。用一个假的 ffmpeg（第 1 段正常结束，第 2 段一直等着）
#[cfg(unix)]
#[tokio::test]
async fn export_cancelled_from_phone_leaves_nothing() {
    if !have_ffmpeg() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let t = setup().await;
    std::fs::write(t.core.paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    let (_, c) = paired(&t).await;
    let src = t.core.paths.movies.join("片子.mp4");
    make_clip(&src);
    let id = t.core.import_file(&src, None, None).await.unwrap();
    c.edl_set(id, &json!({"segments": [{"id": 1, "start": 1.0, "end": 3.0}, {"id": 2, "start": 5.0, "end": 8.0}, {"id": 3, "start": 12.0, "end": 14.0}]})).await.unwrap();
    // 关键帧先用真的 ffprobe 读好（之后换成假的 ffmpeg，ffprobe 在它旁边找，转给真的）
    c.keyframes(id, None, None).await.unwrap();
    let bin = t._dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let cnt = bin.join("count");
    let script = |name: &str, body: String| {
        let p = bin.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    script("ffprobe-slow", "exec ffprobe \"$@\"".into());
    let ff = script("ffmpeg-slow", format!("for a; do out=\"$a\"; done\nn=$(cat '{c}' 2>/dev/null || echo 0)\necho $((n+1)) > '{c}'\nprintf 'half' > \"$out\"\nif [ \"$n\" -ge 1 ]; then exec sleep 30; fi\nexit 0", c = cnt.display()));
    t.core.patch_settings(&json!({"hwEncode": false, "ffmpegPath": ff})).unwrap();
    let files = |t: &T| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&t.core.paths.movies).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        v.extend(std::fs::read_dir(&t.core.paths.work).into_iter().flatten().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("edl-")));
        v.sort();
        v
    };
    assert_eq!(files(&t), ["片子.mp4"]);
    let before = t.core.lib.count().unwrap();
    let mut sub = c.subscribe();
    let task = c.export(&proto::ExportReq { id, lossless: true, join: true, only: None }).await.unwrap();
    let tid = task["id"].as_u64().unwrap();
    // 等到做到第 2 段（假的 ffmpeg 停在那里）
    let at = next_where(&mut sub, |e| matches!(e, RemoteEvent::Export(v) if v["id"] == tid && v["step"] == json!([2, 3]))).await;
    let RemoteEvent::Export(at) = at else { unreachable!() };
    assert_eq!(at["st"], "run", "{at}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(files(&t).len() > 1, "这时候应该有写了一半的东西：{:?}", files(&t));
    assert_eq!(c.exports().await.unwrap()[0]["step"], json!([2, 3]));
    assert!(c.export_cancel(tid).await.unwrap());
    let end = next_where(&mut sub, |e| matches!(e, RemoteEvent::Export(v) if v["id"] == tid && v["st"] != "run")).await;
    let RemoteEvent::Export(end) = end else { unreachable!() };
    assert_eq!((end["st"].as_str(), end["err"].as_str()), (Some("cancel"), Some("CANCELLED")), "{end}");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(files(&t), ["片子.mp4"], "取消以后不留文件");
    assert_eq!(t.core.lib.count().unwrap(), before, "素材库里没有多东西");
    assert_eq!(c.exports().await.unwrap()[0]["st"], "cancel");
}

/// 换个封装的那一份：MKV 里的 H.264 加 AAC 判成要换封装，准备好以后带 Range 取，取到的是一份 MP4
#[tokio::test]
async fn remuxed_stream_for_the_phone() {
    if !have_ffmpeg() {
        return;
    }
    let t = setup().await;
    std::fs::write(t.core.paths.settings(), r#"{"autoUpdate": false}"#).unwrap();
    let (_, c) = paired(&t).await;
    let mp4 = t.core.paths.movies.join("片子.mp4");
    make_clip(&mp4);
    let mkv = t.core.paths.movies.join("片子.mkv");
    assert!(std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(&mp4).args(["-c", "copy"]).arg(&mkv).status().unwrap().success());
    let id = t.core.import_file(&mkv, None, None).await.unwrap();
    let p = c.playable(id).await.unwrap();
    assert_eq!((p["play"].as_str(), p["reason"].as_str()), (Some("remux"), Some("container")), "{p}");
    assert!(!p.to_string().contains("Movies"));
    assert_eq!(error_code(&c.stream_range(id, 0, 9).await.unwrap_err()), Some(code::NOT_FOUND), "还没准备好");
    let t0 = std::time::Instant::now();
    let ready = loop {
        let r = c.prepare(id).await.unwrap();
        if r["state"] == "ready" {
            break r;
        }
        assert_eq!(r["state"], "running", "{r}");
        assert!(t0.elapsed() < Duration::from_secs(30));
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let total = ready["bytes"].as_u64().unwrap();
    let (head, n) = c.stream_range(id, 0, 11).await.unwrap();
    assert_eq!(n, total);
    assert_eq!(&head[4..8], b"ftyp", "开头是 MP4 的文件头");
    let (tail, _) = c.stream_range(id, total - 10, total + 99).await.unwrap();
    assert_eq!(tail.len(), 10);
    // 原文件照旧能按原样取
    let (orig, _) = c.file_range(id, 0, 3).await.unwrap();
    assert_eq!(orig, [0x1A, 0x45, 0xDF, 0xA3], "原文件是 MKV");
}
