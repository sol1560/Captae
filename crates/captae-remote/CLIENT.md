# captae-remote 接入说明（给 crates/captae-mobile 和两个 App）

手机在同一个 Wi-Fi 下遥控电脑上的 Captae。电脑端（`server` 特性）由桌面端开；手机端用这里的 Rust 客户端（`client` 特性），由 `crates/captae-mobile` 包成 UniFFI 接口给 Swift / Kotlin。
设计在 `work/mobile/PLAN.md` 5.3，实测记录在 `work/mobile/M2.md`。1.0 起手机也能连自己部署的服务器（同一套接口，另一种连法），见第 8 节。

## 1. 依赖怎么写

```toml
# crates/captae-mobile/Cargo.toml
captae-remote = { path = "../captae-remote", default-features = false, features = ["client"] }
# Android 想用 Rust 做 Bonjour 发现时再加 "discover"；iOS 不加（见第 4 节）
```

`client` 不依赖 captae-core，只有 reqwest（rustls + ring）、tokio-rustls、tokio-tungstenite、spake2。证书校验不看系统根证书，所以手机上不需要 `rustls-platform-verifier`。

## 2. 要包出去的接口

| Rust | 做什么 | 给 App 的建议写法 |
|---|---|---|
| `proto::PairLink::parse(s)` | 扫到的字符串 → 配对链接；不是 Captae 的二维码回 None | `parsePairLink(String) -> PairLink?` |
| `client::pair_qr(&link, &PhoneHello)` | 扫码配对 | `async pairQr(link, phone) throws -> Credentials` |
| `client::pair_code(host, port, "123456", &PhoneHello)` | 发现 + 6 位数配对 | `async pairCode(host, port, digits, phone) throws -> Credentials` |
| `Client::connect(creds)` / `Client::new(creds)` | 连一台配对过的电脑（`new` 不联网） | 一台电脑一个对象 |
| `client.reconnect()` / `add_hosts(..)` / `credentials()` | 换网络、Bonjour 发现新地址后重新找；拿排好序的地址存回去 | |
| `client.me()` `jobs()` `add(&AddJob)` `action(id, "pause")` `set_variant(id, i)` `choose_entries(id, ids)` `probe(url)` | 任务 | |
| `client.library(&LibQuery)` `asset(id)` `thumb(id)` `file_range(id, a, b)` `download_to(id, path, progress)` | 素材库、存到手机（断点续传；续传按位置写，上一次被中途丢掉时还没落盘的写入不会错位） | `download_to` 包成带 `CancelToken` 的长任务（UniFFI 的 async 不能取消，和 M1 的做法一样） |
| `client.categories()` `cues(id, lang)` `cues_search(q, kind, per)` | 素材库的分类、某条素材的逐句字幕、搜台词（都只读；电脑端 1.0 起有，见第 7 节末尾） | |
| `client.subscribe()` / `subscribe_every(最长间隔)` → `Subscription::recv()` | 实时事件，断了自动重连（`subscribe` 最多 30 秒找一次；captae-mobile 用 `subscribe_every(15 秒)`，PLAN 5.3） | 包成回调接口（`RemoteListener.onEvent(event)`），丢掉订阅就停 |
| `client::error_code(&e)` / `remote_error(&e)` | 错误代码、下载失败详情 `fail`、配对码还能试几次 `left` | 包成带 `code` 字段的错误枚举 |

`PhoneHello { name, platform }`：`name` 写在电脑上「已配对的手机」和下载列表「来自 iPhone」里（iOS 16 起 `UIDevice.name` 只给「iPhone」，就用它；Android 用设备名），`platform` 是 `ios` / `android`。

## 3. 存什么、存哪

`Credentials { name, fp, hosts, port, token, device }`：
- `token`（设备令牌，256 位）存 iOS 钥匙串 / Android Keystore，别的字段可以放 App Group / 普通存储。
- `fp`（证书指纹）是这台电脑的身份：地址会变，指纹不变。Bonjour 发现到的 TXT 里有 `fp`，按它认出是哪一台，再 `add_hosts`。
- 每次 `reconnect` 成功以后把 `credentials()` 存回去（连上的地址排到第一个）。

## 4. 发现电脑

Bonjour 服务类型 `_captae._tcp`，实例名是电脑名，TXT：`v=1`（协议版本）、`fp=<证书指纹>`、`name=<电脑名>`。
- **iOS**：用 `NWBrowser` 找 `_captae._tcp`（Info.plist 写 `NSBonjourServices = ["_captae._tcp"]` 和 `NSLocalNetworkUsageDescription`）。
  Rust 的 `discover` 特性要自己收发组播，iOS 上需要 Apple 特批的 `com.apple.developer.networking.multicast`，所以不用。
- **Android**：系统 NSD（`NsdManager`），或者打开 `discover` 特性用 `discover::discover(Duration)`。
- TXT 里的 `fp` 没有经过验证，只用来认出是哪一台；连接时一律按配对时存下的指纹钉死。

## 5. 错误代码

服务端（`proto::code`）：`UNAUTHORIZED`（没配对、被撤销 → 删掉这台电脑的令牌，提示重新配对）、`NOT_ALLOWED`（白名单外）、`BAD_REQUEST`、`NOT_FOUND`、
`PAIR_EXPIRED`（配对码过期）、`PAIR_WRONG`（6 位数不对，带 `left`）、`PAIR_VOID`（错 5 次作废）、`PAIR_CLOSED`（电脑上没在显示配对码 / 码用过了）、`RANGE`、`FAILED`（带 `fail` 时和桌面端同一套 15 个错误码）。
客户端（`client::code`）：`UNREACHABLE`（不在同一个 Wi-Fi、电脑没开）、`CERT_MISMATCH`（不是配对过的那台，或者电脑重新生成了证书）、`PAIR_MISMATCH`（6 位数输错，或者有人冒充电脑）、`BAD_LINK`。
错误里的 `message` 只给开发者看；给人看的文字由 App 按代码写（照 `work/mobile/design/BRIEF.md` 的说法）。

## 6. 实时事件

`RemoteEvent`：`Connected`、`Jobs(快照)`、`Job(任务)`、`JobRemoved(id)`、`Finished { id, title, asset_id }`、`Library`、`Disconnected { reason, retry_in }`、`Revoked`。
- 每次连上（包括重连）先收到一份 `Jobs` 快照：用它**整个替换**电脑上的任务列表，断线期间漏掉的变化就补上了。
- 任务的字段和桌面端 `Job` 一样（`apps/desktop/src/lib/types.ts`），去掉了电脑上的文件路径和本机封面路径；`from` 是从哪台手机加的。
- 电脑每 20 秒发一次 ping，60 秒什么都没收到就当断了；重连等 1、2、4… 最多 30 秒。`Revoked` 以后不再重连。

## 7. 接口一览（HTTPS，`/v1`，除了配对都要 `Authorization: Bearer <令牌>`）

| 方法 | 路径 | 说明 |
|---|---|---|
| GET | `/v1/info` | 不用令牌：`{app, v, version, name, caps}`。`caps` 是 1.0 第 4 阶段加的：这台电脑会什么（见下面「能力」），0.5.0 没有这一项 |
| POST | `/v1/pair` | 扫码：`{code, name, platform}` → `{token, device, name}` |
| POST | `/v1/pair/start`、`/v1/pair/finish` | 6 位数（SPAKE2，`client::pair_code` 里做好了） |
| GET | `/v1/me` | `{device, name, computer, version}` |
| GET / POST | `/v1/jobs` | 任务列表 / 加任务 `{url, quality?, format?, audio_only?, preset?, section?}`，多了别的字段整个拒掉。`section`（只下一段，1.0 第 4 阶段）是 `{start, end?, precise?}`，秒 |
| POST | `/v1/jobs/{id}/action` | `{action}`：toggle / pause / resume / now / up / down / cancel / remove / retry / segretry / pickgo / stop |
| POST | `/v1/jobs/{id}/variant` | `{index}`：M3U8 选清晰度 |
| POST | `/v1/jobs/{id}/entries` | `{ids}`：播放列表选条目 |
| POST | `/v1/probe` | `{url}`：读取信息（电脑上读，不带登录状态） |
| GET | `/v1/library` | `?q&kind&site&format&days&tag&category&limit&offset` → `{items, total}`。`category` 是分类编号（1.0 加的，可选），`0` = 未分类 |
| GET | `/v1/library/{id}`、`/thumb`、`/file` | 素材、封面、文件（`Range`、`If-Range`、`ETag`） |
| GET | `/v1/categories` | 1.0 加的，只读：`{items: [{id, name, desc, sort, count, …}], none}`，`none` 是未分类的条数 |
| GET | `/v1/cues` | 1.0 加的，只读：`?id=<素材编号>&lang=<可选>` → `{lang, langs, cues: [{start, end, text}]}`。不给 `lang` 是原文那一份；素材没有逐句字幕时 `cues` 是空的；没有这条素材是 404 |
| GET | `/v1/cues/search` | 1.0 加的，只读（搜台词）：`?q=<要找的字>&kind=<video\|audio，可选>&per=<每个素材给前几句，默认 3，最多 20>` → `{total, assets, groups: [{asset, lines: [{start, end, text}], more}]}`，最多 50 个素材；`asset` 和 `/v1/library` 里的一样 |
| GET / PUT | `/v1/library/{id}/edl` | 1.0 第 4 阶段：读写剪辑方案 `{v, segments: [{id, start, end}], cut: [秒], pad}`（`docs/DESIGN.md` 6.2）。`PUT` 整份换掉，回整理过的一份 |
| GET | `/v1/library/{id}/keyframes` | `?from&to`（可选）→ `{keys: [秒], total, from, to}` |
| GET | `/v1/library/{id}/frame` | `?tier=<每张隔多少毫秒>&idx=<第几张>` → 一张 JPEG（时间轴的小图） |
| GET | `/v1/library/{id}/waveform` | `?n=<几个，默认 150>&from&to` → `{peaks: [0–1]}` |
| GET | `/v1/library/{id}/playable` | 手机的系统播放器能不能放：`{play: direct / remux / no, reason?, container, video?, video_tag?, pix_fmt?, audio?, bytes}` |
| POST | `/v1/library/{id}/prepare` | 换个封装的那一份（`remux` 时用）：`{state: ready / running, pct, bytes?}`，没好就再问 |
| GET | `/v1/library/{id}/stream` | 带 `Range` 取换好封装的那一份（和 `/file` 一样的写法） |
| GET / POST | `/v1/exports` | 手机发起的导出，新的在前 / 按存着的剪辑方案导出 `{id, lossless?, join?, only?}` → `{task}`，马上回、后台接着做 |
| POST | `/v1/exports/{任务}/cancel` | `{ok}`。只认手机发起的导出，别的后台任务 404 |
| GET | `/v1/events` | WebSocket。1.0 第 4 阶段多一种：`{"type": "export", "task": {id, assetId, title, pct, st: run / ok / err / cancel, note, step: [第几段, 共几段], err, files, secs, ranges, assetIds}}` |

**能力**（`/v1/info` 的 `caps`，名字在 `proto::cap`）：`categories`、`cues`、`cues_search`、`section`、`edl`、`timeline`（关键帧、小图、带范围的波形）、`export`、`playable`；
`frames_search`（画面搜索，`GET /v1/frames/search?q&kind`）只在电脑上现在搜得了时才报（模型下好了、开关开着、自检没说用不了）；回 `{status, total, groups: [{asset, hits: [{at, score}], more}]}`，`status` 是 `ok` / `indexing` / `off` / `no_model` / `unusable` 里的一个，小图按「素材 + 第几秒」走 `/v1/library/{id}/frame` 取。客户端的 `Client::caps()` 读它，`captae-mobile` 的 `RemoteHub` 每条新方法先看它再发请求（`crates/captae-mobile/REMOTE.md` 第 13 节）。
回给手机的东西里没有电脑上的路径：出错的说明里带路径的换成一句不带路径的（`ops::lan::scrub`），导出的结果只给素材编号。

其余一律 403 `NOT_ALLOWED`：改设置、读 cookies / 登录状态、AI 助手、删素材、插件那套接口都没有。

**新旧搭配**：协议版本还是 1，上面标着「1.0 加的」「1.0 第 4 阶段」那几项是加出来的，旧客户端不用它们时什么都不变。新客户端先看 `caps`，电脑没报的不调、不带（0.5.0 没有 `caps`，就是一样都不会）。
真的调到了旧的电脑端（0.5.0 和更早的）时：
`/v1/categories`、`/v1/cues`、`/v1/cues/search` 回 403 `NOT_ALLOWED`（当成「这台电脑还不支持」，把入口藏掉）；`/v1/library` 带了 `category` 回 400 `BAD_REQUEST`（旧的电脑端不认的参数整个拒掉），
所以不筛分类时不要带这个参数（`LibQuery.category` 为 `None` 时不会发出去）。电脑端的版本在 `/v1/info`、`/v1/me` 的 `version` 里。

手机能带什么、看到什么这套规则（加任务只认那几个字段、任务和素材里没有电脑上的路径）在核心库的 `ops::lan`，和后端接口 `captae-api` 的 `Lan` 入口是同一份，见 `docs/DESIGN.md` 第 16 节。

已经包好的 UniFFI 接口（`RemoteHub`）和 App 要接的东西见 `crates/captae-mobile/REMOTE.md`。

## 8. 自己部署的服务器（1.0 第 3 阶段）

同一套 `/v1/*` 也寄在自己部署的服务器程序里（`crates/captae-server`，特性 `host`：`server::Remote::hosted`、`hosted_router`），手机在哪都连得上。
客户端多一种连法，调接口、实时事件、断点续传是同一份代码。设计见 `docs/DESIGN.md` 17.11（服务器）和 18.9（手机）。

| Rust | 做什么 |
|---|---|
| `proto::ServerLink::parse(s)` / `to_uri()` | 服务器网页上「设置 › 手机」的二维码：`captae://server?u=<https 的对外地址>&c=<一次性配对值>&n=<名字>`。地址不是 https、带路径或用户名密码的回 None |
| `proto::server_origin(s)` | 把对外地址规整成 `https://主机[:端口]`；不合要求回 None |
| `client::pair_server(&link, &PhoneHello, &ServerOptions)` | 拿配对值换令牌 → `ServerCredentials { name, id, origin, token, device }`。`id` 是服务器自己的编号（地址换了它不变） |
| `Client::for_server(creds, &ServerOptions)` | 连一台配对过的服务器（不联网）。之后 `me()`、`jobs()`、`library()`、`file_range()`、`download_to()`、`subscribe()`…… 和连电脑时一样用 |
| `ServerOptions { proxy, platform_tls }` | 手机上设的代理；iOS / Android 上用不用系统的证书校验（Android 要 App 先初始化 `rustls-platform-verifier`） |

和连电脑不一样的地方：

- **证书**：系统的校验（iOS / Android 上是 `rustls-platform-verifier`，别的系统是 reqwest 带的根证书），不钉指纹、看域名。
  App 可以再加一道：`client::set_server_trust_check(Arc<dyn Fn(证书链的 DER, 主机名) -> bool>)`（整个进程一份，只有第一次设的生效），
  系统的校验过了以后还要它点头，不点头就是 `CERT_UNTRUSTED`。Android 上用它照 App 的网络安全配置再判一次
  （`rustls-platform-verifier` 在 Android 上不看那份配置，用户装的根证书它也认），iOS 上不设。
- **只发 https**，跟着跳转时也是；跳到别的主机（对象存储的限时地址）时不带 `Authorization`。
- **走代理**（`ServerOptions.proxy`）；连接超时 12 秒（公网，按用量计费的平台上第一下要把实例叫醒）。
- **实时事件**：用同一个 HTTP 客户端发升级请求（只说 HTTP/1.1 的那一个），升级好的连接交给 tungstenite；关闭码 4001 / 4002 的意思不变。
- **`/v1/info` 也要令牌**（局域网里不用）；**配对只有一条** `POST /v1/pair {code, name, platform}` → `{token, device, name, id}`，没有 `/v1/pair/start`、`/finish`（403）。
- **只有服务器自己说的才算被撤销**：回应的 JSON 里 `code` 是 `UNAUTHORIZED` 才回 `Revoked` / `UNAUTHORIZED`。502、503、504（反向代理、平台、服务器上的开关关着）当成 `UNREACHABLE`。

客户端多两个代码（`client::code`）：`CERT_UNTRUSTED`（服务器的证书这台手机不认）、`NOT_CAPTAE`（配对时对面回的不是 Captae 的样子：地址不对，或者服务器太旧没有这个入口）。

**测试**：特性 `test-roots`（只在 dev-dependencies 里开）给 `testing::https(router)`：在本机起一个 https 服务，证书由测试现造的根证书签，同一个进程里连服务器的客户端另外信它。
`crates/captae-server` 和 `crates/captae-mobile` 的测试用它走真的 TLS。

