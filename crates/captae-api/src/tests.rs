//! 接口的测试：对着临时目录里的 `Core` 起一个只听 127.0.0.1 的服务，用 HTTP 客户端去调。
//! 覆盖：70 条命令每条至少调一次、权限表（没登记的 403、手机调不了主人才能调的）、按入口多管的那层参数、
//! `/files` 的越界路径、`/events` 收得到任务事件。
//!
//! 要外部工具的命令：本机有 ffmpeg / ffprobe 时真的跑（和核心库的端到端测试一样）；yt-dlp、Python 用假程序（sh 脚本），
//! 不联网、不装东西。没有 ffmpeg 时那几条命令照样调一次，只核对它确实进到了命令里（回的是命令自己的失败，不是 403 / 参数不对）。
//! 假程序是 sh 脚本，所以「70 条命令每条调一次」那一项只在 unix 跑（和核心库里写成大段 sh 的测试一样）；别的几项各平台都跑。

// Windows 上那一项不编译，只给它用的几个帮手（假的登录存储、生成测试视频……）就没人用了，不为这个报警告
#![cfg_attr(not(unix), allow(dead_code, unused_mut, unused_imports))]

use crate::{Api, Caller, Entry, COMMANDS, ELSEWHERE};
use captae_core::library::NewAsset;
use captae_core::ops::login::{Fut, LoginJar};
use captae_core::{tr, Core, Options, Paths};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct T {
    dir: tempfile::TempDir,
    core: Core,
    http: reqwest::Client,
    /// `http://127.0.0.1:<端口>`
    base: String,
    /// 调过哪些命令（最后核对 70 条都调过）
    called: Mutex<BTreeSet<String>>,
}

/// 调一次的结果
#[derive(Debug)]
struct R {
    status: u16,
    code: Option<String>,
    body: Value,
}

impl R {
    #[track_caller]
    fn ok(self) -> Value {
        assert_eq!(self.status, 200, "{:?}", self.body);
        self.body
    }

    /// 命令确实跑了：成功，或者是命令自己的失败（不是 403、不是参数不对）
    #[track_caller]
    fn ran(self) -> R {
        assert!(self.status == 200 || self.code.as_deref() == Some("FAILED"), "{self:?}");
        if self.status != 200 {
            assert!(self.body.as_str().is_some_and(|s| !s.is_empty()), "失败回的是一句话的字符串：{self:?}");
        }
        self
    }

    #[track_caller]
    fn failed(self) -> String {
        assert_eq!((self.status, self.code.as_deref()), (400, Some("FAILED")), "{:?}", self.body);
        self.body.as_str().expect("失败回的是一句话的字符串").to_string()
    }

    #[track_caller]
    fn forbidden(self) {
        assert_eq!((self.status, self.code.as_deref()), (403, Some("NOT_ALLOWED")), "{:?}", self.body);
        assert!(self.body.is_string());
    }

    #[track_caller]
    fn bad_request(self) {
        assert_eq!((self.status, self.code.as_deref()), (400, Some("BAD_REQUEST")), "{:?}", self.body);
        assert!(self.body.is_string());
    }
}

/// 把一个路由挂在 127.0.0.1 的随机端口上，回地址
async fn listen(router: axum::Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(l, router).await.unwrap();
    });
    format!("http://{addr}")
}

async fn open_core(dir: &Path) -> Core {
    let paths = Paths::portable(dir);
    paths.ensure().unwrap();
    // 不自动更新下载引擎；代理指到本机一个没人听的端口：测试里任何往外面去的请求都马上失败，不真的联网
    std::fs::write(paths.settings(), r#"{"autoUpdate": false, "proxyMode": "manual", "proxy": "http://127.0.0.1:9"}"#).unwrap();
    Core::open(Options { paths, sidecar_dir: None, restore: false }).await.unwrap()
}

async fn setup_with(entry: Entry, f: impl FnOnce(Api) -> Api) -> T {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path()).await;
    let api = f(Api::new(core.clone(), entry));
    // 调用方的认证中间件会把「是哪台设备」放进请求：测试里固定放一台叫 iPad 的
    let router = api.router().layer(axum::Extension(Caller { name: "iPad".into() }));
    let base = listen(router).await;
    T { dir, core, http: reqwest::Client::builder().no_proxy().build().unwrap(), base, called: Mutex::new(BTreeSet::new()) }
}

async fn setup(entry: Entry) -> T {
    setup_with(entry, |a| a).await
}

impl T {
    async fn call(&self, cmd: &str, args: Value) -> R {
        self.called.lock().unwrap().insert(cmd.to_string());
        let r = self.http.post(format!("{}/api/{cmd}", self.base)).json(&args).send().await.unwrap();
        let status = r.status().as_u16();
        let code = r.headers().get("x-captae-code").map(|v| v.to_str().unwrap().to_string());
        let text = r.text().await.unwrap();
        R { status, code, body: serde_json::from_str(&text).unwrap_or_else(|_| panic!("{cmd} 回的不是 JSON：{text}")) }
    }

    async fn get(&self, path_and_query: &str) -> reqwest::Response {
        self.http.get(format!("{}{path_and_query}", self.base)).send().await.unwrap()
    }

    async fn file(&self, p: &Path) -> reqwest::Response {
        self.http.get(format!("{}/files", self.base)).query(&[("p", p.to_str().unwrap())]).send().await.unwrap()
    }

    /// 直接往素材库里放一条（不经过 ffprobe）
    fn asset(&self, kind: &str, title: &str, path: &Path) -> i64 {
        self.core.lib.add(&NewAsset { kind: kind.into(), title: title.into(), path: path.to_path_buf(), format: "MP4".into(), size: 1, ..Default::default() }).unwrap()
    }

    async fn events(&self) -> Ws {
        let (ws, _) = tokio_tungstenite::connect_async(format!("{}/events", self.base.replace("http://", "ws://"))).await.unwrap();
        Ws(ws)
    }
}

struct Ws(tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>);

impl Ws {
    /// 等下一条满足条件的事件（最多 20 秒）
    async fn next_where(&mut self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let m = self.0.next().await.expect("事件通道断了").unwrap();
                if let tokio_tungstenite::tungstenite::Message::Text(t) = m {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if f(&v) {
                        return v;
                    }
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("20 秒内没等到事件：{what}"))
    }
}

fn have_ffmpeg() -> bool {
    let ok = |bin: &str| std::process::Command::new(bin).arg("-version").output().is_ok_and(|o| o.status.success());
    ok("ffmpeg") && ok("ffprobe")
}

/// 用 ffmpeg 生成一段 2 秒的测试视频（有画面有声音）
fn make_clip(to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    let st = std::process::Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=10:duration=2", "-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "5", "-c:a", "aac", "-shortest"])
        .arg(to)
        .status()
        .unwrap();
    assert!(st.success(), "ffmpeg 没生成测试视频");
}

/// 写一个能直接运行的 sh 脚本。在子进程里写：测试是多线程跑的，这个进程里留着写入句柄时别的线程正好起子进程，
/// Linux 上运行这个脚本会报 Text file busy（同核心库 tools::testkit::write_script）
#[cfg(unix)]
fn write_script(p: &Path, body: &str) {
    use std::io::Write;
    let mut c = std::process::Command::new("sh").arg("-c").arg("cat > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(p).stdin(std::process::Stdio::piped()).spawn().unwrap();
    c.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
    assert!(c.wait().unwrap().success(), "写不了脚本 {}", p.display());
}

/// 假的 yt-dlp：问版本回一个版本号；读取（-J）回一个两条视频的播放列表；别的报错
#[cfg(unix)]
fn fake_ytdlp(dir: &Path) -> PathBuf {
    let p = dir.join("yt-dlp");
    let entry = |id: &str, n: u32| format!(r#"{{"id":"{id}","title":"第{n}个","duration":3,"url":"https://www.youtube.com/watch?v={id}","webpage_url":"https://www.youtube.com/watch?v={id}","playlist_index":{n}}}"#);
    let list = format!(r#"{{"_type":"playlist","id":"PLtest","title":"测试列表","entries":[{},{}]}}"#, entry("aaaaaaaaaa1", 1), entry("aaaaaaaaaa2", 2));
    write_script(
        &p,
        &format!(
            "#!/bin/sh\nfor a; do case \"$a\" in --version) echo 2026.01.01; exit 0;; --list-impersonate-targets) exit 0;; esac; done\nfor a; do if [ \"$a\" = \"-J\" ]; then echo '{list}'; exit 0; fi; done\necho 'ERROR: Unsupported URL' >&2\nexit 1\n"
        ),
    );
    p
}

/// 假的登录存储：记着一组 cookies，按域名删
#[derive(Default)]
struct FakeJar {
    cookies: Mutex<Vec<captae_core::login::Cookie>>,
    deleted: Mutex<Vec<String>>,
}

/// 测试里留一份、交给接口一份
struct SharedJar(Arc<FakeJar>);

impl LoginJar for SharedJar {
    fn all(&self) -> Fut<Vec<captae_core::login::Cookie>> {
        let v = self.0.cookies.lock().unwrap().clone();
        Box::pin(async move { Ok(v) })
    }
    fn delete(&self, domains: Vec<String>) -> Fut<usize> {
        let mut c = self.0.cookies.lock().unwrap();
        let before = c.len();
        c.retain(|x| !domains.iter().any(|d| x.related_to(d)));
        let n = before - c.len();
        self.0.deleted.lock().unwrap().extend(domains);
        Box::pin(async move { Ok(n) })
    }
}

fn cookie(domain: &str, name: &str) -> captae_core::login::Cookie {
    serde_json::from_value(json!({"domain": domain, "name": name, "value": "v", "path": "/", "secure": true, "expirationDate": 4102444800.0_f64})).unwrap()
}

// ------------------------------------------------------------------ 70 条命令

/// 70 条命令每条至少调一次（`Web` 入口：主人，全部能调），能核对结果的核对结果
#[cfg(unix)]
#[tokio::test]
async fn every_command_is_called() {
    let jar = Arc::new(FakeJar::default());
    let j2 = jar.clone();
    let t = setup_with(Entry::Web, move |a| a.with_login_jar(Arc::new(SharedJar(j2))).with_mcp_command("captae-test")).await;
    let ffmpeg = have_ffmpeg();
    eprintln!("本机{} ffmpeg / ffprobe：转换、剪辑、拼接、胶片条、波形{}", if ffmpeg { "有" } else { "没有" }, if ffmpeg { "真的跑" } else { "只核对进到了命令里" });
    let movies = t.core.paths.movies.clone();
    std::fs::create_dir_all(&movies).unwrap();
    let mut ws = t.events().await;

    // ---------------- 启动、设置、状态
    let boot = t.call("boot", json!({})).await.ok();
    assert_eq!((boot["mcpCommand"].as_str(), boot["libraryCount"].as_u64(), boot["jobs"].as_array().map(Vec::len)), (Some("captae-test"), Some(0), Some(0)));
    assert_eq!(boot["settings"]["autoUpdate"], false);
    assert!(boot["tools"].as_array().is_some_and(|l| !l.is_empty()) && boot["lang"].is_string() && boot["systemLang"].is_string());
    // 请求体可以是空的（没有参数的命令）
    let r = t.http.post(format!("{}/api/library_count", t.base)).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.json::<Value>().await.unwrap()), (200, json!(0)));
    assert_eq!(t.call("js_log", json!({"level": "info", "msg": "接口测试"})).await.ok(), Value::Null);

    // 假的 yt-dlp、假的 Python（语音转文字的环境里那个）：后面读订阅、查工具状态、装语音转文字都不联网
    let ytdlp = fake_ytdlp(t.dir.path());
    let venv_py = t.core.paths.data.join("venv/bin/python3");
    std::fs::create_dir_all(venv_py.parent().unwrap()).unwrap();
    write_script(&venv_py, "#!/bin/sh\necho 'no module' >&2\nexit 1\n");
    // 外部工具用哪个程序不能从网页入口改（guard.rs）：假的 yt-dlp 直接设给核心库
    assert_eq!(t.call("set_settings", json!({"patch": {"concurrency": 2, "ytdlpPath": ytdlp}})).await.status, 400);
    assert_eq!(t.core.settings().concurrency, captae_core::Settings::default().concurrency, "被拒的那一次什么都没改");
    t.core.patch_settings(&json!({"ytdlpPath": ytdlp})).unwrap();
    let s = t.call("set_settings", json!({"patch": {"concurrency": 2}})).await.ok();
    assert_eq!((s["concurrency"].as_u64(), s["ytdlpPath"].as_str()), (Some(2), ytdlp.to_str()));
    assert_eq!(t.core.settings().concurrency, 2);
    ws.next_where("设置变了", |v| v["type"] == "settings" && v["settings"]["concurrency"] == 2).await;
    // 网页版的保存位置：给的是服务器上真实的路径
    assert_eq!(t.call("save_dir_label", json!({})).await.ok(), json!(movies.display().to_string()));
    let deps = t.call("deps_status", json!({})).await.ok();
    let dep = |k: &str| deps.as_array().unwrap().iter().find(|d| d["key"] == k).cloned().unwrap_or_default();
    assert_eq!((dep("ytdlp")["ok"].as_bool(), dep("ytdlp")["version"].as_str()), (Some(true), Some("2026.01.01")));
    assert!(dep("whisper")["models"].is_array(), "语音转文字那一项带着已经下好的模型：{deps}");
    // 装语音转文字：环境里的 Python 是假的，装到 pip 那一步就失败；是一个后台任务（kind = setup）
    t.call("install_whisper", json!({"model": "tiny"})).await.failed();
    ws.next_where("装语音转文字的任务结束", |v| v["type"] == "task" && v["task"]["kind"] == "setup" && v["task"]["st"] == "err").await;
    let eng = t.call("engine_status", json!({})).await.ok();
    assert!(eng.is_object() && eng["autoUpdate"] == false, "{eng}");
    // Captae Engine 卡：五个组成部分都列着，站点解析的版本跟着 Captae
    let parts = t.call("engine_parts", json!({})).await.ok();
    let keys: Vec<&str> = parts["parts"].as_array().unwrap().iter().filter_map(|p| p["key"].as_str()).collect();
    assert!(["sites", "ytdlp", "ffmpeg", "aria2", "deno"].iter().all(|k| keys.contains(k)), "{parts}");
    assert_eq!((parts["version"].as_str(), parts["autoUpdate"].as_bool()), (Some(env!("CARGO_PKG_VERSION")), Some(false)), "{parts}");
    // 检查更新：代理指到没人听的端口，查不到；回的是一份报告（里面写着没查成），不是接口错误
    let rep = t.call("engine_update", json!({"force": false})).await.ok();
    assert!(rep.is_object(), "{rep}");
    let px = t.call("proxy_status", json!({})).await.ok();
    assert_eq!(px["mode"], "manual", "{px}");

    // ---------------- 下载任务
    // 视频号没有几档可选，不去解析（别的链接要 yt-dlp 和网络，读格式表在核心库里测）
    t.call("probe_link", json!({"url": "https://weixin.qq.com/sph/Abc123"})).await.failed();
    // 有几条链接时不猜是哪一条
    t.call("probe_link", json!({"url": "https://example.com/a https://example.com/b"})).await.failed();
    let job = t.call("add_job", json!({"req": {"url": "http://127.0.0.1:9/movie.mp4", "origin": "ui"}})).await.ok();
    let jid = job["id"].as_u64().unwrap();
    ws.next_where("新任务", |v| v["type"] == "job" && v["job"]["id"] == jid).await;
    assert!(t.core.job(jid).is_some());
    t.call("pause_all", json!({})).await.ok();
    t.call("resume_all", json!({})).await.ok();
    t.call("job_action", json!({"id": jid, "action": "pause"})).await.ran();
    // 这条任务不是 M3U8、也没在等选条目：两条命令都进到了核心库里，各自说做不了
    t.call("set_variant", json!({"id": jid, "idx": 0})).await.ran();
    t.call("choose_entries", json!({"id": jid, "ids": ["all"]})).await.ran();
    assert_eq!(t.call("job_action", json!({"id": jid, "action": "cancel"})).await.ok(), Value::Null);
    ws.next_where("任务被移除", |v| v["type"] == "job_removed" && v["id"] == jid).await;
    assert!(t.core.job(jid).is_none());
    t.call("job_action", json!({"id": jid, "action": "pause"})).await.failed();
    t.call("job_action", json!({"id": jid, "action": "delete_files"})).await.bad_request();
    // 网页版加任务不许带保存位置和原始参数
    t.call("add_job", json!({"req": {"url": "http://127.0.0.1:9/a.mp4", "output_dir": "/tmp"}})).await.bad_request();
    t.call("add_job", json!({"req": {"url": "http://127.0.0.1:9/a.mp4", "raw_args": ["--exec", "touch /tmp/x"]}})).await.bad_request();
    assert!(t.core.jobs().is_empty());
    t.core.push_sniffed(serde_json::from_value(json!({"url": "https://example.com/v.m3u8", "kind": "m3u8", "title": "嗅探到的", "page_url": "https://example.com/"})).unwrap());
    assert_eq!(t.core.sniffed().len(), 1);
    t.call("take_sniffed", json!({"url": "https://example.com/v.m3u8"})).await.ok();
    assert!(t.core.sniffed().is_empty());

    // ---------------- 素材库
    let clip = movies.join("clip.mp4");
    let other = movies.join("第二段.mp4");
    let (a, b) = if ffmpeg {
        make_clip(&clip);
        std::fs::copy(&clip, &other).unwrap();
        let r = t.call("library_import", json!({"paths": [clip, other]})).await.ok();
        ws.next_where("放进素材库的进度", |v| v["type"] == "import" && v["total"] == 2).await;
        ws.next_where("素材库变了", |v| v["type"] == "library").await;
        let added = r["added"].as_array().unwrap();
        assert_eq!((added.len(), r["skipped"].as_u64()), (2, Some(0)), "{r}");
        (added[0].as_i64().unwrap(), added[1].as_i64().unwrap())
    } else {
        std::fs::write(&clip, b"not a real video").unwrap();
        std::fs::write(&other, b"not a real video").unwrap();
        t.call("library_import", json!({"paths": [clip]})).await.ran();
        (t.asset("video", "clip", &clip), t.asset("video", "第二段", &other))
    };
    // 网页版只认保存位置下面的文件
    t.call("library_import", json!({"paths": ["/etc/hosts"]})).await.bad_request();
    // 剪辑换上的声音也一样：只认素材库里的、保存位置下面的（安全扫描 F12）
    for p in [json!("/etc/hosts"), json!(t.core.paths.settings()), json!("clip.mp4"), json!(""), json!(1)] {
        t.call("task_trim", json!({"id": a, "opts": {"start": 0, "end": 1, "replace_audio": p}})).await.bad_request();
    }
    assert_eq!(t.call("library_count", json!({})).await.ok(), json!(2));
    let page = t.call("library_query", json!({"q": {"limit": 10}})).await.ok();
    assert_eq!((page["total"].as_u64(), page["all"].as_u64(), page["items"].as_array().map(Vec::len)), (Some(2), Some(2), Some(2)));
    assert!(page["sites"].is_array() && page["tags"].is_array());
    assert_eq!(page["items"].as_array().unwrap().iter().find(|x| x["id"] == a).unwrap()["path"].as_str(), clip.to_str(), "主人看得到服务器上的路径（播放要用）");
    let got = t.call("library_get", json!({"id": a})).await.ok();
    assert_eq!((got["id"].as_i64(), got["type"].as_str()), (Some(a), Some("video")));
    assert_eq!(t.call("library_get", json!({"id": 9999})).await.ok(), Value::Null);
    t.call("library_get", json!({})).await.bad_request();
    t.call("library_get", json!({"id": "不是数字"})).await.bad_request();
    assert_eq!(t.call("library_tags", json!({"id": a, "add": "教程"})).await.ok(), json!(["教程"]));
    assert_eq!(t.call("library_tags", json!({"id": a, "remove": "教程"})).await.ok(), json!([]));
    // 逐句字幕、搜台词
    let cue = |s: f64, text: &str| captae_core::subtitle::Cue { start: s, end: s + 1.0, text: text.into() };
    t.core.lib.set_cues(a, "zh", "site", &[cue(0.0, "你好，欢迎来到这一期节目"), cue(1.0, "今天讲怎么下载视频")]).unwrap();
    let cues = t.call("library_cues", json!({"id": a})).await.ok();
    assert_eq!((cues["lang"].as_str(), cues["langs"].clone(), cues["cues"].as_array().map(Vec::len)), (Some("zh"), json!(["zh"]), Some(2)));
    let found = t.call("library_cues_search", json!({"q": "下载视频", "per": 3, "kind": "video"})).await.ok();
    assert_eq!((found["total"].as_u64(), found["groups"][0]["asset"]["id"].as_i64(), found["groups"][0]["lines"][0]["text"].as_str()), (Some(1), Some(a), Some("今天讲怎么下载视频")), "{found}");
    // 查重
    let dl = movies.join("下载过的.mp4");
    std::fs::write(&dl, b"x").unwrap();
    let did = t.core.lib.add(&NewAsset { kind: "video".into(), title: "下载过的".into(), path: dl.clone(), source_url: "https://example.com/watch/1".into(), ..Default::default() }).unwrap();
    assert_eq!(t.call("library_find_url", json!({"url": "https://example.com/watch/1"})).await.ok(), json!({"id": did, "title": "下载过的"}));
    assert_eq!(t.call("library_find_url", json!({"url": "https://example.com/watch/2"})).await.ok(), Value::Null);
    // 胶片条、波形、字幕面板
    if ffmpeg {
        let frames = t.call("library_frames", json!({"id": a, "n": 3})).await.ok();
        let frames: Vec<PathBuf> = serde_json::from_value(frames).unwrap();
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|f| f.is_file() && f.starts_with(t.core.paths.thumbs.join("strip"))), "{frames:?}");
        let wave: Vec<f32> = serde_json::from_value(t.call("library_waveform", json!({"id": a, "n": 16})).await.ok()).unwrap();
        assert_eq!(wave.len(), 16);
        assert!(std::fs::read_dir(t.core.paths.thumbs.join("wave")).unwrap().count() == 1, "波形缓存成了文件");
        assert_eq!(serde_json::from_value::<Vec<f32>>(t.call("library_waveform", json!({"id": a, "n": 16})).await.ok()).unwrap(), wave);
        let tracks = t.call("subtitle_tracks", json!({"id": a})).await.ok();
        assert_eq!((tracks["tracks"].clone(), tracks["err"].clone(), tracks["hasAudio"].as_bool()), (json!([]), Value::Null, Some(true)), "{tracks}");
        assert!(tracks["whisper"].is_boolean() && tracks["canBurn"].is_boolean());
    } else {
        t.call("library_frames", json!({"id": a, "n": 3})).await.ran();
        t.call("library_waveform", json!({"id": a, "n": 16})).await.ran();
        t.call("subtitle_tracks", json!({"id": a})).await.ran();
    }
    // 复刻的整站里第一页的定格版
    let site = t.core.paths.documents.join("example.com");
    std::fs::create_dir_all(site.join("snapshots")).unwrap();
    std::fs::write(site.join("captae-site.json"), r#"{"version":1,"start":"https://example.com/","pages":[{"url":"https://example.com/","snapshot":"../../etc/passwd"},{"url":"https://example.com/a","snapshot":"snapshots/p02.html"}]}"#).unwrap();
    let sid = t.asset("site", "example.com", &site);
    assert_eq!(t.call("site_snapshot", json!({"id": sid})).await.ok(), Value::Null, "文件还没有");
    std::fs::write(site.join("snapshots/p02.html"), "<html></html>").unwrap();
    assert_eq!(t.call("site_snapshot", json!({"id": sid})).await.ok(), json!(site.join("snapshots/p02.html").display().to_string()));
    t.call("site_snapshot", json!({"id": a})).await.failed();

    // ---------------- 后台任务
    assert_eq!(t.call("task_cancel", json!({"id": 9999})).await.ok(), json!(false));
    if ffmpeg {
        let r = t.call("task_convert", json!({"id": a, "format": "MP3"})).await.ok();
        let out = PathBuf::from(r["path"].as_str().unwrap());
        assert!(out.is_file() && out.extension().is_some_and(|e| e == "mp3"), "{r}");
        let conv = t.core.lib.get(r["assetId"].as_i64().unwrap()).unwrap().unwrap();
        assert_eq!((conv.kind.as_str(), conv.parent_id), ("audio", Some(a)));
        ws.next_where("转换任务做完", |v| v["type"] == "task" && v["task"]["kind"] == "convert" && v["task"]["st"] == "ok" && v["task"]["assetId"] == a).await;
        let r = t.call("task_trim", json!({"id": a, "opts": {"start": 0.0, "end": 1.0}})).await.ok();
        assert!(Path::new(r["path"].as_str().unwrap()).is_file() && r["assetId"].is_i64(), "{r}");
        let r = t.call("task_concat", json!({"ids": [a, b]})).await.ok();
        assert!(Path::new(r["path"].as_str().unwrap()).is_file(), "{r}");
        let r = t.call("task_cut_lines", json!({"lines": [{"id": a, "start": 0.2, "end": 0.8}]})).await.ok();
        assert!(Path::new(r["path"].as_str().unwrap()).is_file(), "{r}");
    } else {
        t.call("task_convert", json!({"id": a, "format": "MP3"})).await.ran();
        t.call("task_trim", json!({"id": a, "opts": {"start": 0.0, "end": 1.0}})).await.ran();
        t.call("task_concat", json!({"ids": [a, b]})).await.ran();
        t.call("task_cut_lines", json!({"lines": [{"id": a, "start": 0.2, "end": 0.8}]})).await.ran();
    }
    // ---------------- 简单剪辑：剪辑方案、关键帧、时间轴的小图和波形、按方案导出
    assert_eq!(t.call("edl_get", json!({"id": a})).await.ok(), json!({"v": 1, "segments": [], "cut": [], "pad": 0.3}), "没存过：默认的");
    t.call("edl_get", json!({"id": 9999})).await.failed();
    t.call("edl_set", json!({"id": a})).await.bad_request();
    let plan = json!({"segments": [{"id": 1, "start": 0.2, "end": 0.9}, {"id": 2, "start": 1.2, "end": 1.9}], "cut": [1.0], "pad": 0.5});
    if ffmpeg {
        let saved = t.call("edl_set", json!({"id": a, "edl": plan})).await.ok();
        assert_eq!((saved["v"].as_u64(), saved["segments"].as_array().map(Vec::len), saved["cut"].clone(), saved["pad"].as_f64()), (Some(1), Some(2), json!([1.0]), Some(0.5)), "{saved}");
        assert_eq!(t.call("edl_get", json!({"id": a})).await.ok(), saved);
        // 段超出片长：存不进去，原来的还在
        t.call("edl_set", json!({"id": a, "edl": {"segments": [{"id": 1, "start": 0, "end": 99}]}})).await.failed();
        assert_eq!(t.call("edl_get", json!({"id": a})).await.ok(), saved);
        // 关键帧（测试片半秒一个）：整条的、一截里的（两头各多带一个）
        let keys = t.call("library_keyframes", json!({"id": a})).await.ok();
        assert_eq!((keys["total"].as_u64(), keys["keys"].clone()), (Some(4), json!([0.0, 0.5, 1.0, 1.5])), "{keys}");
        assert_eq!(t.call("library_keyframes", json!({"id": a, "from": 0.6, "to": 0.9})).await.ok()["keys"], json!([0.5, 1.0]));
        // 时间轴的小图和一段波形
        let frames: Vec<PathBuf> = serde_json::from_value(t.call("library_frames_at", json!({"id": a, "from": 0, "to": 2, "n": 4, "lane": "测试"})).await.ok()).unwrap();
        assert_eq!(frames.len(), 4);
        assert!(frames.iter().all(|f| f.is_file() && f.starts_with(t.core.paths.thumbs.join("strip"))), "{frames:?}");
        assert_eq!(t.call("library_frames_at", json!({"id": a, "n": 0, "lane": "测试"})).await.ok(), json!([]), "这个 lane 不要了");
        let wave: Vec<f32> = serde_json::from_value(t.call("library_waveform", json!({"id": a, "n": 20, "from": 0.5, "to": 1.5})).await.ok()).unwrap();
        assert_eq!(wave.len(), 20);
        // 导出：无损拼成一条（每段从关键帧开始）；是一个后台任务（kind = export，带第几段）；结果挂在原素材下面、标成片段
        let r = t.call("task_export_edl", json!({"id": a, "opts": {"lossless": true, "join": true}})).await.ok();
        assert!(Path::new(r["path"].as_str().unwrap()).is_file(), "{r}");
        assert_eq!((r["files"].as_u64(), r["ranges"].clone()), (Some(1), json!([[0.0, 0.9], [1.0, 1.9]])), "{r}");
        let made = t.core.lib.get(r["assetId"].as_i64().unwrap()).unwrap().unwrap();
        assert_eq!((made.parent_id, made.clip), (Some(a), true));
        let ev = ws.next_where("导出任务做完", |v| v["type"] == "task" && v["task"]["kind"] == "export" && v["task"]["st"] == "ok" && v["task"]["assetId"] == a).await;
        assert_eq!(ev["task"]["step"], json!([2, 2]), "{ev}");
        // 精确、各自导出：一段一个文件；只导出一段
        let r = t.call("task_export_edl", json!({"id": a, "opts": {"lossless": false, "join": false}})).await.ok();
        assert_eq!((r["files"].as_u64(), r["assetIds"].as_array().map(Vec::len)), (Some(2), Some(2)), "{r}");
        assert_eq!(t.call("task_export_edl", json!({"id": a, "opts": {"only": 2}})).await.ok()["files"], 1);
    } else {
        t.call("edl_set", json!({"id": a, "edl": plan})).await.ran();
        t.call("library_keyframes", json!({"id": a})).await.ran();
        t.call("library_frames_at", json!({"id": a, "n": 4})).await.ran();
        t.call("library_waveform", json!({"id": a, "n": 20, "from": 0.5, "to": 1.5})).await.ran();
        t.call("task_export_edl", json!({"id": a})).await.ran();
    }
    t.call("task_export_edl", json!({"id": 9999})).await.failed();
    t.call("library_keyframes", json!({})).await.bad_request();

    // 给人看的话跟着界面语言走（CI、容器里是英文），和词表里的那一句比，不按中文字判断
    assert_eq!(t.call("task_concat", json!({"ids": [a]})).await.failed(), tr!("至少选两段视频"));
    t.call("task_cut_lines", json!({"lines": []})).await.failed();
    t.call("task_trim", json!({"id": a, "opts": {"start": 1.0, "end": 0.5}})).await.failed();
    t.call("task_convert", json!({"id": 9999, "format": "MP3"})).await.failed();
    // 字幕：素材没有来源网址，只要网站字幕时取不到；是一个后台任务（kind = subtitle）
    t.call("task_subtitle", json!({"id": a, "opts": {"source": "platform", "format": "srt"}, "burn": false})).await.failed();
    ws.next_where("字幕任务结束", |v| v["type"] == "task" && v["task"]["kind"] == "subtitle" && v["task"]["st"] == "err").await;

    // ---------------- 预设
    let preset = json!({"name": "接口测试", "steps": ["转为 MP3", "一个看不懂的步骤"], "agent": false});
    assert_eq!(t.call("preset_check", json!({"preset": preset})).await.ok(), json!([true, false]));
    assert_eq!(t.call("set_presets", json!({"presets": [preset]})).await.ok(), Value::Null);
    assert_eq!(t.core.presets().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["接口测试"]);
    // 试运行：马上回任务编号，每一步从事件通道来（界面传的参数名是驼峰的 assetId）
    let trial = t.call("preset_trial", json!({"preset": {"name": "试", "steps": ["转为 MP3"]}, "assetId": a})).await.ok();
    assert_eq!((trial["assetId"].as_i64(), trial["task"].is_u64()), (Some(a), true), "{trial}");
    let step = ws.next_where("预设试运行的一步", |v| v["type"] == "preset_step" && v["task"] == trial["task"]).await;
    assert_eq!((step["step"]["index"].as_u64(), step["step"]["step"].as_str()), (Some(0), Some("转为 MP3")));
    ws.next_where("试运行结束", |v| v["type"] == "task" && v["task"]["id"] == trial["task"] && v["task"]["st"] != "run").await;
    assert_eq!(t.call("preset_trial", json!({"preset": {"name": "试", "steps": []}, "asset_id": 9999})).await.failed(), tr!("素材不存在"));

    // ---------------- 分类
    let c1 = t.call("category_save", json!({"name": "教程"})).await.ok().as_i64().unwrap();
    let c2 = t.call("category_save", json!({"name": "音乐", "desc": "歌和现场"})).await.ok().as_i64().unwrap();
    assert_eq!(t.call("category_save", json!({"id": c1, "name": "教程和讲解"})).await.ok(), json!(c1));
    t.call("category_save", json!({"id": 9999, "name": "没有的"})).await.failed();
    t.call("asset_set_category", json!({"ids": [a], "cat": c1})).await.ok();
    let cats = t.call("library_categories", json!({})).await.ok();
    let names = |v: &Value| v["items"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().to_string(), c["count"].as_u64().unwrap_or(0))).collect::<Vec<_>>();
    assert_eq!(names(&cats), [("教程和讲解".to_string(), 1), ("音乐".to_string(), 0)], "{cats}");
    t.call("category_reorder", json!({"ids": [c2, c1]})).await.ok();
    assert_eq!(names(&t.call("library_categories", json!({})).await.ok()).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["音乐", "教程和讲解"]);
    t.call("category_merge", json!({"from": c1, "into": c2})).await.ok();
    assert_eq!(names(&t.call("library_categories", json!({})).await.ok()), [("音乐".to_string(), 1)]);
    t.call("asset_set_category", json!({"ids": [a], "cat": null})).await.ok();
    t.call("category_delete", json!({"id": c2})).await.ok();
    let cats = t.call("library_categories", json!({})).await.ok();
    assert_eq!((names(&cats).len(), cats["none"].as_u64()), (0, Some(t.core.lib.count().unwrap())), "{cats}");
    assert_eq!(t.call("ai_tags_clear", json!({})).await.ok(), json!(0));
    // 没填 AI 模型：估算照样给（里面说还没配），整理、测试连接各自说先去填
    t.call("categorize_estimate", json!({})).await.ran();
    t.call("categorize_propose", json!({})).await.failed();
    t.call("categorize_rest", json!({})).await.failed();
    t.call("categorize_apply", json!({"edits": []})).await.ran();
    assert_eq!(t.call("categorize_discard", json!({})).await.ok(), Value::Null);
    t.call("llm_test", json!({})).await.failed();

    // ---------------- 订阅（假的 yt-dlp 回一个两条视频的播放列表）
    let v = t.call("subs_list", json!({})).await.ok();
    assert_eq!(v["subs"], json!([]), "{v}");
    let v = t.call("sub_add", json!({"url": "https://www.youtube.com/playlist?list=PLtest", "mode": "notify", "fmt": "best"})).await.ok();
    let sub = &v["subs"][0];
    assert_eq!((sub["title"].as_str(), sub["kind"].as_str(), sub["mode"].as_str(), sub["fresh"].as_i64()), (Some("测试列表"), Some("playlist"), Some("notify"), Some(0)), "{v}");
    let sub_id = sub["id"].as_i64().unwrap();
    ws.next_where("订阅变了", |v| v["type"] == "subs").await;
    assert_eq!(t.call("sub_add", json!({"url": "https://www.youtube.com/playlist?list=PLtest"})).await.failed(), tr!("已经订阅过了"));
    let v = t.call("sub_update", json!({"id": sub_id, "mode": "auto", "fmt": "mp3"})).await.ok();
    assert_eq!((v["subs"][0]["mode"].as_str(), v["subs"][0]["fmt"].as_str()), (Some("auto"), Some("mp3")));
    let v = t.call("sub_check", json!({"id": sub_id})).await.ok();
    assert_eq!(v["checked"], json!({"n": 1, "fresh": 0, "failed": 0}), "查了一个：{v}");
    t.call("sub_check", json!({})).await.ok();
    t.call("sub_item", json!({"id": 9999, "act": "skip"})).await.ran();
    let v = t.call("sub_remove", json!({"id": sub_id})).await.ok();
    assert_eq!(v["subs"], json!([]));

    // ---------------- 登录状态
    let sites = t.call("login_sites", json!({})).await.ok();
    let yt = |v: &Value| v.as_array().unwrap().iter().find(|s| s["site"] == "youtube").cloned().unwrap();
    assert_eq!(yt(&sites)["state"], "out", "{sites}");
    *jar.cookies.lock().unwrap() = vec![cookie(".youtube.com", "SAPISID"), cookie(".google.com", "SID"), cookie(".bilibili.com", "buvid3")];
    assert_eq!(yt(&t.call("login_sites", json!({})).await.ok())["state"], "in");
    assert!(t.core.logins().get("youtube").is_some(), "登录着、Captae 没记下来的补一条");
    let out = t.call("login_logout", json!({"site": "youtube"})).await.ok();
    assert_eq!(out, json!({"site": "youtube", "removed": 2}), "YouTube 连 Google 的一起清");
    assert!(jar.deleted.lock().unwrap().iter().any(|d| d == "google.com"));
    assert!(t.core.logins().get("youtube").is_none());
    assert_eq!(yt(&t.call("login_sites", json!({})).await.ok())["state"], "out");
    assert!(t.call("login_logout", json!({"site": "不是网站"})).await.failed().contains("不是网站"));

    // ---------------- 搜画面：这个测试里没有模型（captae-api 依赖核心库时不开 vision 特性），三条命令都不报错，状态说得清
    let st = t.call("frame_index_status", json!({})).await.ok();
    assert_eq!((st["model"]["have"].as_bool(), st["indexed"].as_u64(), st["paused"].as_bool()), (Some(false), Some(0), Some(false)), "{st}");
    // 要下多少跟着清单里这个平台用的那一组走（macOS 是 int8 的 412 MB，Linux、Windows 是 fp16 的 785 MB），不写死
    let manifest = captae_core::vision::manifest::Manifest::builtin();
    assert_eq!(st["model"]["bytes"].as_u64(), Some(manifest.bytes()));
    assert_eq!(manifest.model, captae_core::vision::Precision::current().model());
    assert!(matches!(manifest.bytes(), 412_354_647 | 785_264_785), "{}", manifest.bytes());
    assert!(st["model"].get("unusable").is_none(), "没有模型时不说「用不了」：{st}");
    let found = t.call("library_frames_search", json!({"q": "有猫的镜头", "kind": "video"})).await.ok();
    assert_eq!((found["total"].as_u64(), found["groups"].as_array().map(Vec::len), found["status"]["model"]["have"].as_bool()), (Some(0), Some(0), Some(false)), "{found}");
    t.call("library_frames_search", json!({})).await.bad_request();
    assert_eq!(t.call("frame_index_set", json!({"action": "pause", "on": true})).await.ok()["paused"], true);
    assert_eq!(t.call("frame_index_set", json!({"action": "pause", "on": false})).await.ok()["paused"], false);
    assert_eq!(t.call("frame_index_set", json!({"action": "enable", "on": false})).await.ok()["enabled"], false);
    t.call("frame_index_set", json!({"action": "不认识的"})).await.failed();
    t.call("frame_index_set", json!({})).await.bad_request();

    // ---------------- 最后：移除一条素材；70 条都调过
    let r = t.call("library_remove_missing", json!({"ids": [did, 9999]})).await.ok();
    assert_eq!(r, json!({"done": [9999], "back": [did], "failed": []}), "文件还在的不去掉");
    t.call("library_remove_missing", json!({})).await.bad_request();
    t.call("library_remove", json!({"id": did})).await.ok();
    assert!(t.core.lib.get(did).unwrap().is_none() && dl.is_file(), "只去掉记录，不碰文件");
    t.call("library_remove", json!({"id": did})).await.failed();
    let called = t.called.lock().unwrap().clone();
    let missing: Vec<&str> = COMMANDS.iter().map(|c| c.name).filter(|n| !called.contains(*n)).collect();
    assert!(missing.is_empty(), "这些命令没调到：{missing:?}");
    assert_eq!(called.len(), COMMANDS.len());
}

/// 表里登记的每条命令在 `cmds::run` 里都接上了：不带参数调一遍，回的不能是「不允许」
/// （写漏了的命令会落到 `run` 最后那个分支）。不带参数时要参数的命令回「参数不对」，不会真的去做事
#[tokio::test]
async fn every_command_is_wired() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path()).await;
    let api = Api::new(core, Entry::Desktop);
    // 这几条不要参数、又要跑一会儿或者要联网的，上面那个测试里调过，这里跳过
    let slow = ["deps_status", "install_whisper", "engine_status", "engine_parts", "engine_update", "categorize_propose", "categorize_rest", "llm_test", "sub_check"];
    for c in COMMANDS.iter().filter(|c| !slow.contains(&c.name)) {
        if let Err(f) = crate::cmds::run(&api, c.name, &crate::cmds::Args(json!({}))).await {
            assert_ne!(f.code(), "NOT_ALLOWED", "{} 在权限表里，cmds::run 里没接上", c.name);
        }
    }
    assert_eq!(crate::cmds::run(&api, "reveal", &crate::cmds::Args(json!({}))).await.unwrap_err().code(), "NOT_ALLOWED");
}

// ------------------------------------------------------------------ 权限

/// 没登记的一律 403；手机调不了主人才能调的；手机能调的那几条回去的东西里没有电脑上的路径
#[tokio::test]
async fn entries_and_allow_list() {
    let web = setup(Entry::Web).await;
    let lan = setup(Entry::Lan).await;
    let desktop = setup(Entry::Desktop).await;

    // 桌面端另外 62 条命令（加入 Apple Music：M2 6 条、M3 2 条；多选移到废纸篓 1 条；导入 cookies.txt 1 条；用户交流群 1 条；每次下载都问存到哪 1 条；关窗口时留在后台 1 条）、随便编的名字：三个入口都是 403
    for t in [&web, &lan, &desktop] {
        for (cmd, _) in ELSEWHERE {
            t.call(cmd, json!({})).await.forbidden();
        }
        for cmd in ["no_such_command", "library_trash", "open_path", "copy_files", "boot%2F..", "boot%20", "BOOT"] {
            t.call(cmd, json!({})).await.forbidden();
        }
    }
    // 表里的 70 条：手机只调得到登记了 Lan 的那 14 条，别的全是 403；连请求体不是 JSON 也先看权限
    let mut lan_ok = vec![];
    for c in COMMANDS {
        let r = lan.http.post(format!("{}/api/{}", lan.base, c.name)).body("{不是 JSON").send().await.unwrap();
        match (c.entries.contains(&Entry::Lan), r.status().as_u16()) {
            (true, 400) => lan_ok.push(c.name),
            (false, 403) => assert_eq!(r.headers()["x-captae-code"], "NOT_ALLOWED", "{}", c.name),
            (allowed, st) => panic!("{}：表里 Lan = {allowed}，回了 {st}", c.name),
        }
    }
    assert_eq!(lan_ok.len(), 14, "{lan_ok:?}");
    // 改设置、删素材：网页版的主人能调，手机不能
    lan.call("set_settings", json!({"patch": {"concurrency": 9}})).await.forbidden();
    assert_ne!(lan.core.settings().concurrency, 9);
    assert_eq!(web.call("set_settings", json!({"patch": {"concurrency": 5}})).await.ok()["concurrency"], 5);
    let f = lan.dir.path().join("Movies/a.mp4");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, b"x").unwrap();
    let id = lan.asset("video", "一条素材", &f);
    lan.call("library_remove", json!({"id": id})).await.forbidden();
    lan.call("library_remove_missing", json!({"ids": [id]})).await.forbidden();
    lan.call("library_tags", json!({"id": id, "add": "x"})).await.forbidden();
    lan.call("category_save", json!({"name": "手机建的"})).await.forbidden();
    lan.call("boot", json!({})).await.forbidden();
    assert!(lan.core.lib.get(id).unwrap().is_some());
    // 网页版不能改保存位置；桌面端入口不管这一层
    web.call("set_settings", json!({"patch": {"saveDir": "/tmp"}})).await.bad_request();
    assert_eq!(web.core.settings().save_dir, "");
    let d = desktop.dir.path().join("别处");
    assert_eq!(desktop.call("set_settings", json!({"patch": {"saveDir": d}})).await.ok()["saveDir"].as_str(), d.to_str());
    assert_eq!(desktop.call("save_dir_label", json!({})).await.ok().as_str(), d.to_str());

    // 手机也不能连事件通道、不能按路径取文件
    assert_eq!(lan.get("/events").await.status().as_u16(), 403);
    assert_eq!(lan.file(&f).await.status().as_u16(), 403);
    assert_eq!(web.get("/events").await.status().as_u16(), 400, "网页版能连（这里不是 WebSocket 握手，所以是 400 不是 403）");

    // 手机能调的：只读的分类、逐句字幕、搜台词
    lan.core.lib.add_category("教程", "", "user").unwrap();
    assert_eq!(lan.call("library_categories", json!({})).await.ok()["items"][0]["name"], "教程");
    lan.core.lib.set_cues(id, "zh", "site", &[captae_core::subtitle::Cue { start: 0.0, end: 1.0, text: "今天讲怎么下载视频".into() }]).unwrap();
    assert_eq!(lan.call("library_cues", json!({"id": id})).await.ok()["cues"][0]["text"], "今天讲怎么下载视频");
    let s = lan.call("library_cues_search", json!({"q": "下载视频"})).await.ok();
    assert_eq!((s["total"].as_u64(), s["groups"][0]["asset"]["id"].as_i64()), (Some(1), Some(id)));
    assert!(s["groups"][0]["asset"].get("path").is_none() && s["groups"][0]["asset"]["hasThumb"] == false, "{s}");
    // 手机也能搜画面（只读）；开关、下载模型不行
    let f = lan.call("library_frames_search", json!({"q": "下载视频"})).await.ok();
    assert_eq!((f["total"].as_u64(), f["groups"].as_array().map(Vec::len)), (Some(0), Some(0)), "{f}");
    lan.call("frame_index_set", json!({"action": "download"})).await.forbidden();
    lan.call("frame_index_status", json!({})).await.forbidden();
    // 素材：没有电脑上的路径
    let page = lan.call("library_query", json!({"q": {"limit": 5000}})).await.ok();
    let item = &page["items"][0];
    assert_eq!((item["title"].as_str(), item.get("path"), item.get("thumb"), item["hasThumb"].as_bool()), (Some("一条素材"), None, None, Some(false)), "{page}");
    let one = lan.call("library_get", json!({"id": id})).await.ok();
    assert!(one.get("path").is_none() && one["id"] == id);
    assert_eq!(lan.call("library_get", json!({"id": 9999})).await.ok(), Value::Null);
    // 加任务：只认那几个字段，来源记成这台设备；任务里没有路径
    for extra in [
        json!({"output_dir": "/tmp"}),
        json!({"raw_args": ["--exec", "touch /tmp/x"]}),
        json!({"headers": {"Cookie": "a=b"}}),
        json!({"cookies": [{"name": "a", "value": "b"}]}),
        json!({"origin": "ui"}),
        json!({"record_live": true}),
        json!({"threads": 16}),
    ] {
        let mut req = json!({"url": "https://example.com/a.mp4"});
        req.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        lan.call("add_job", json!({"req": req})).await.bad_request();
    }
    for u in ["file:///etc/passwd", "ftp://x/a.mp4", "javascript:alert(1)", ""] {
        lan.call("add_job", json!({"req": {"url": u}})).await.bad_request();
    }
    assert!(lan.core.jobs().is_empty());
    let j = lan.call("add_job", json!({"req": {"url": " http://127.0.0.1:9/movie.mp4 ", "quality": "720p", "audio_only": false}})).await.ok();
    assert_eq!((j["from"].as_str(), j.get("path")), (Some("iPad"), None), "{j}");
    let jid = j["id"].as_u64().unwrap();
    assert_eq!(lan.core.job(jid).unwrap().from.as_deref(), Some("iPad"));
    lan.call("job_action", json!({"id": jid, "action": "cancel"})).await.ok();
    lan.call("set_variant", json!({"id": jid, "idx": 0})).await.ran();
    lan.call("choose_entries", json!({"id": jid, "ids": ["all"]})).await.ran();
}

// ------------------------------------------------------------------ 文件

#[tokio::test]
async fn files_stay_inside_the_save_locations() {
    let t = setup(Entry::Web).await;
    let p = &t.core.paths;
    let movie = p.movies.join("片段 1.mp4");
    std::fs::create_dir_all(&p.movies).unwrap();
    let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&movie, &data).unwrap();
    std::fs::create_dir_all(p.thumbs.join("strip")).unwrap();
    let thumb = p.thumbs.join("strip/1.jpg");
    std::fs::write(&thumb, b"jpeg").unwrap();

    // 整个取
    let r = t.file(&movie).await;
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap(), r.headers()["accept-ranges"].to_str().unwrap()), (200, "video/mp4", "bytes"));
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert!(r.headers().get("content-disposition").is_none());
    let etag = r.headers()["etag"].to_str().unwrap().to_string();
    assert_eq!(r.bytes().await.unwrap().as_ref(), data.as_slice());
    let r = t.file(&thumb).await;
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "image/jpeg"));
    // 一段、从某处到最后、最后几个字节、超出文件大小
    let range = |v: &str| t.http.get(format!("{}/files", t.base)).query(&[("p", movie.to_str().unwrap())]).header("range", v.to_string());
    let r = range("bytes=10-19").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-range"].to_str().unwrap(), r.headers()["content-length"].to_str().unwrap()), (206, "bytes 10-19/300000", "10"));
    assert_eq!(r.bytes().await.unwrap().as_ref(), &data[10..20]);
    let r = range("bytes=299990-").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.bytes().await.unwrap().as_ref()), (206, &data[299_990..]));
    let r = range("bytes=-5").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.bytes().await.unwrap().as_ref()), (206, &data[299_995..]));
    let r = range("bytes=300000-300010").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-range"].to_str().unwrap()), (416, "bytes */300000"));
    // If-Range：对得上给一段；文件换过了（对不上）整个重新给
    let r = range("bytes=0-9").header("if-range", &etag).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 206);
    let r = range("bytes=0-9").header("if-range", "\"old\"").send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.bytes().await.unwrap().len()), (200, data.len()));
    // 下载到这台设备
    let r = t.http.get(format!("{}/files", t.base)).query(&[("p", movie.to_str().unwrap()), ("dl", "1")]).send().await.unwrap();
    assert_eq!(r.headers()["content-disposition"].to_str().unwrap(), "attachment; filename*=UTF-8''%E7%89%87%E6%AE%B5%201.mp4");
    // HEAD 也行（播放器先问大小）
    let r = t.http.head(format!("{}/files", t.base)).query(&[("p", movie.to_str().unwrap())]).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-length"].to_str().unwrap()), (200, "300000"));

    // 数据目录里的素材库、设置、队列、登录记录：都不给
    t.core.patch_settings(&json!({"proxy": "http://user:secret@127.0.0.1:9"})).unwrap();
    std::fs::write(p.data.join("queue.json"), "[]").unwrap();
    std::fs::write(p.data.join("control.json"), r#"{"token":"x"}"#).unwrap();
    std::fs::create_dir_all(p.data.join("remote")).unwrap();
    std::fs::write(p.data.join("remote/state.json"), "{}").unwrap();
    assert!(p.db().is_file() && p.settings().is_file());
    let outside = t.dir.path().join("outside.txt");
    std::fs::write(&outside, b"secret").unwrap();
    let mut denied: Vec<PathBuf> = vec![
        p.db(),
        p.settings(),
        p.data.join("queue.json"),
        p.data.join("control.json"),
        p.data.join("remote/state.json"),
        p.data.clone(),
        // 往上走
        p.movies.join("../data/settings.json"),
        p.movies.join("..").join("outside.txt"),
        p.thumbs.join("../settings.json"),
        PathBuf::from("/etc/hosts"),
        p.movies.join("../../../../../../../../etc/hosts"),
        outside.clone(),
        // 文件夹、不存在的、相对路径
        p.movies.clone(),
        p.movies.join("没有这个文件.mp4"),
        PathBuf::from("片段 1.mp4"),
        PathBuf::from("Movies/片段 1.mp4"),
        PathBuf::new(),
    ];
    // 符号链接：保存位置里的链接指到外面、指到数据目录里，都不给；指回保存位置里面的可以
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("/etc/hosts", p.movies.join("hosts.mp4")).unwrap();
        symlink(p.settings(), p.movies.join("settings.mp4")).unwrap();
        symlink(&p.data, p.movies.join("data-dir")).unwrap();
        symlink(&outside, p.thumbs.join("outside.jpg")).unwrap();
        symlink(t.dir.path(), p.pictures.join("up")).unwrap_or_else(|_| {
            std::fs::create_dir_all(&p.pictures).unwrap();
            symlink(t.dir.path(), p.pictures.join("up")).unwrap()
        });
        denied.extend([p.movies.join("hosts.mp4"), p.movies.join("settings.mp4"), p.movies.join("data-dir/settings.json"), p.thumbs.join("outside.jpg"), p.pictures.join("up/outside.txt"), p.pictures.join("up/data/settings.json")]);
        symlink(&movie, p.movies.join("link.mp4")).unwrap();
        assert_eq!(t.file(&p.movies.join("link.mp4")).await.status().as_u16(), 200);
        // 经过链接绕一圈回到保存位置里面的：解开以后在里面，给
        assert_eq!(t.file(&p.pictures.join("up/Movies/片段 1.mp4")).await.status().as_u16(), 200);
    }
    for d in &denied {
        let r = t.file(d).await;
        assert_eq!(r.status().as_u16(), 404, "{}", d.display());
        let body = r.text().await.unwrap();
        assert!(!body.contains("secret") && body.len() < 40, "{}：{body}", d.display());
    }
    // 没给 p、给了别的参数
    assert_eq!(t.get("/files").await.status().as_u16(), 404);
    assert_eq!(t.get("/files?path=/etc/hosts").await.status().as_u16(), 404);
    // 保存位置被设成了包着数据目录的文件夹：数据目录里的照样不给，别的给
    t.core.patch_settings(&json!({"saveDir": t.dir.path()})).unwrap();
    assert_eq!(t.file(&outside).await.status().as_u16(), 200);
    for d in [p.settings(), p.db(), p.data.join("remote/state.json")] {
        assert_eq!(t.file(&d).await.status().as_u16(), 404, "{}", d.display());
    }
    assert_eq!(t.file(&thumb).await.status().as_u16(), 200);
}

// ------------------------------------------------------------------ 事件

#[tokio::test]
async fn events_are_pushed_as_core_sends_them() {
    let t = setup(Entry::Web).await;
    let mut ws = t.events().await;
    let mut ws2 = t.events().await;
    // 任务事件：加一个任务、取消
    let job = t.call("add_job", json!({"req": {"url": "http://127.0.0.1:9/movie.mp4"}})).await.ok();
    let id = job["id"].as_u64().unwrap();
    let ev = ws.next_where("新任务", |v| v["type"] == "job" && v["job"]["id"] == id).await;
    assert_eq!(ev["job"]["url"], "http://127.0.0.1:9/movie.mp4", "和核心库的 Event 一样，原样转：{ev}");
    assert_eq!(serde_json::to_value(captae_core::Event::Job { job: Box::new(t.core.job(id).unwrap()) }).unwrap()["type"], "job");
    t.call("job_action", json!({"id": id, "action": "cancel"})).await.ok();
    assert_eq!(ws.next_where("任务被移除", |v| v["type"] == "job_removed").await, json!({"type": "job_removed", "id": id}));
    // 后台任务的进度和结果
    let c2 = t.core.clone();
    let done = tokio::spawn(async move {
        c2.run_task("convert", "一个后台任务".into(), Some(7), |rep| async move {
            rep.progress(0.5, "做到一半", Some(3));
            Ok(json!({"ok": true}))
        })
        .await
    });
    let ev = ws.next_where("后台任务开始", |v| v["type"] == "task" && v["task"]["st"] == "run").await;
    assert_eq!((ev["task"]["kind"].as_str(), ev["task"]["title"].as_str(), ev["task"]["assetId"].as_i64()), (Some("convert"), Some("一个后台任务"), Some(7)));
    let ev = ws.next_where("后台任务做完", |v| v["type"] == "task" && v["task"]["st"] == "ok").await;
    assert_eq!((ev["task"]["pct"].as_f64(), ev["task"]["result"].clone()), (Some(100.0), json!({"ok": true})));
    done.await.unwrap().unwrap();
    // 素材库、设置
    t.core.emit_library();
    assert_eq!(ws.next_where("素材库变了", |v| v["type"] == "library").await, json!({"type": "library"}));
    t.call("set_settings", json!({"patch": {"concurrency": 4}})).await.ok();
    assert_eq!(ws.next_where("设置变了", |v| v["type"] == "settings").await["settings"]["concurrency"], 4);
    // 每个连接都收得到
    ws2.next_where("另一个连接也收到任务事件", |v| v["type"] == "job" && v["job"]["id"] == id).await;
    ws2.next_where("另一个连接也收到设置", |v| v["type"] == "settings").await;
}

/// 请求断了命令照样跑完（和 Tauri 的 invoke 一样）：不会留下做了一半的事
#[tokio::test]
async fn a_dropped_request_does_not_abort_the_command() {
    let t = setup(Entry::Web).await;
    let slow = t.dir.path().join("Movies/a.mp4");
    std::fs::create_dir_all(slow.parent().unwrap()).unwrap();
    std::fs::write(&slow, b"x").unwrap();
    let id = t.asset("video", "一条素材", &slow);
    // 把素材库的写入占住半秒：这期间发「加标签」，然后不等回应就断开
    let c2 = t.core.clone();
    let hold = tokio::task::spawn_blocking(move || {
        c2.lib.write(|_| {
            std::thread::sleep(Duration::from_millis(500));
            Ok(())
        })
        .unwrap()
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let req = t.http.post(format!("{}/api/library_tags", t.base)).json(&json!({"id": id, "add": "断开以后加上的"})).timeout(Duration::from_millis(150)).send().await;
    assert!(req.is_err_and(|e| e.is_timeout()), "请求在命令做完之前就断了");
    hold.await.unwrap();
    for _ in 0..100 {
        if t.core.lib.get(id).unwrap().unwrap().tags.iter().any(|x| x == "断开以后加上的") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("请求断了以后命令没有跑完");
}

// ------------------------------------------------------------------ 小东西

#[test]
fn ranges() {
    use crate::files::parse_range;
    assert_eq!(parse_range("bytes=0-9", 100), Some(Ok((0, 9))));
    assert_eq!(parse_range("bytes=90-", 100), Some(Ok((90, 99))));
    assert_eq!(parse_range("bytes=-10", 100), Some(Ok((90, 99))));
    assert_eq!(parse_range("bytes=50-500", 100), Some(Ok((50, 99))));
    assert_eq!(parse_range("bytes=100-", 100), Some(Err(())));
    assert_eq!(parse_range("bytes=5-1", 100), Some(Err(())));
    assert_eq!(parse_range("bytes=0-", 0), Some(Err(())));
    assert_eq!(parse_range("bytes=0-1,5-6", 100), None);
    assert_eq!(parse_range("items=0-1", 100), None);
}

#[tokio::test]
async fn calling_in_process() {
    let dir = tempfile::tempdir().unwrap();
    let core = open_core(dir.path()).await;
    // 桌面端入口：进程内直接调，不经过 HTTP
    let api = Api::new(core.clone(), Entry::Desktop);
    assert_eq!(api.call("library_count", json!({}), None).await.unwrap(), json!(0));
    assert_eq!(api.call("boot", Value::Null, None).await.unwrap()["mcpCommand"], "captae");
    let f = api.call("window_ctl", json!({"action": "close"}), None).await.unwrap_err();
    assert_eq!((f.code(), f.status().as_u16()), ("NOT_ALLOWED", 403));
    assert!(f.message().contains("window_ctl"));
    // 两种键名都认
    let p = dir.path().join("Movies/a.mp4");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"x").unwrap();
    let id = core.lib.add(&NewAsset { kind: "image".into(), title: "图".into(), path: p, ..Default::default() }).unwrap();
    for key in ["assetId", "asset_id"] {
        let e = api.call("preset_trial", json!({"preset": {"name": "试", "steps": []}, key: id + 1}), None).await.unwrap_err();
        assert_eq!(e.code(), "FAILED", "{key}：{e}");
    }
    let e = api.call("preset_trial", json!({"preset": {"name": "试", "steps": []}, "assetId": "x"}), None).await.unwrap_err();
    assert_eq!(e.code(), "BAD_REQUEST");
}
