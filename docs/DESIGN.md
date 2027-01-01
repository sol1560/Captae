# Captae 设计说明

Captae 是 macOS 上的本地媒体获取和管理工具。它分成四块：桌面端负责下载、转换、整理；浏览器插件负责在网页上发现媒体、一键交给 Captae；
命令行 `captae` 同时是浏览器插件的宿主和 AI 助手用的 MCP 服务器；`skills/captae/SKILL.md` 是写给 AI 助手看的说明。
四块共用同一个 Rust 核心库，所以界面、插件、命令行、AI 助手做同一件事时走的是同一段代码。

界面的视觉规范在 `docs/design/README.md`，动效规范在 `docs/MOTION.md`，多语言的写法、词表和术语在 `docs/I18N.md`，许可证在 `docs/LICENSING.md` 和 `THIRD_PARTY_NOTICES.md`。

## 1. 目录

```
crates/captae-core        核心库：Captae Engine（站点解析 sites/、各下载引擎 engine/）、队列、素材库、转换、字幕、预设、登录状态、发给 AI、加入 Apple Music（music/）、MCP、本地控制接口、插件宿主；
                          src/ops/ 是各个入口共用的操作和后台工作（第 16 节）
crates/captae-cli         命令行 captae：MCP stdio、Native Messaging 宿主、probe / download / update / engine / status 等
crates/captae-api         后端接口（只是库）：核心库上面的一份 HTTP + WebSocket 接口和入口权限表（第 16 节）
crates/captae-server      服务器程序（自己部署的网页版）：登录、服务器才有的命令、上传、静态文件，建在 captae-api 上（第 17 节）；镜像在 deploy/docker/，
                          Cloudflare Containers 的部署在 deploy/cloudflare/（17.10）
crates/captae-remote      让手机连接这台电脑：局域网服务、配对、给手机的接口，和手机端用的 Rust 客户端（接口见它的 CLIENT.md）
crates/captae-mobile      手机端（iOS / Android）用的 UniFFI 绑定
apps/desktop/src-tauri    桌面端的 Rust 外壳（Tauri 2）：窗口、登录窗口、各页面用的命令（封装，逻辑在核心库的 ops）、Captae 自己的更新（第 15 节）
apps/desktop/src          桌面端界面（React 19 + Vite），也是插件工具栏面板的源码（extension-popup/）
extension                 Chrome 插件（Manifest V3）：网页里的部件是原生 JS + CSS，工具栏面板是 popup/ 里的构建产物
skills/captae             给 AI 助手的 Skill
scripts                   打包和维护脚本：build-release.sh、fetch-sidecars.sh、check-bundle.sh、gen-licenses.py，以及语音识别脚本 captae_whisper.py
licenses                  附带程序和第三方组件的许可证、源码地址（打进安装包）
docs                      设计、动效、多语言、许可证说明；docs/design 是界面规范
screenshots               新界面的演示版截图
```

## 2. 技术选择

| 部分 | 选择 | 理由 |
|---|---|---|
| 桌面外壳 | Tauri 2 | 安装包小，常驻内存比 Electron 小一个数量级。下载工具要长期挂在后台，这点很重要 |
| 核心逻辑 | Rust | 下载队列、子进程管理、SQLite 都在一个进程里，没有 Node 或 Python 运行时要打包。命令行和 MCP 服务器复用同一个库，行为和界面完全一致 |
| 界面 | React 19 + Vite + TypeScript；组件用 affectUI 的免费组件（MIT），提示条 Sonner，图标 Hugeicons Free，动效 Motion | affectUI 每个组件是一个独立的 .tsx 文件、样式写在文件里，不依赖 Tailwind 和动画库；源码原样放进仓库，颜色和曲线通过它的 CSS 变量统一。付费库只参考，代码不进仓库 |
| 下载 | yt-dlp（附带 deno 解 YouTube 的 JS 验证）、aria2、自写的 M3U8 引擎 | yt-dlp 覆盖上千个网站；aria2 多线程下直链；M3U8 自己写是因为要分片进度格、清晰度倒计时、失败分片单独重试、录直播只在两段之间停，这些 yt-dlp 和 ffmpeg 都给不出来 |
| 转换 | ffmpeg / ffprobe | 事实标准，能只换封装时就不重新编码 |
| 字幕识别 | faster-whisper（Python 子进程） | 速度是原版 Whisper 的几倍，CPU 上也能跑；MIT。用户点「安装」时才装进数据目录里单独的 Python 环境 |
| 素材库 | SQLite + FTS5（trigram 分词） | 单文件，不用装数据库。trigram 对中文不需要分词器，标题、简介、标签、字幕文字一起搜；少于 3 个字时退回 LIKE |
| MCP | 自己实现的 stdio JSON-RPC | 协议面很小（initialize、tools/list、tools/call），自己写比引入 SDK 少依赖；支持 2025-06-18、2025-03-26、2024-11-05 三个版本 |
| 多语言 | 三处各一个小模块（Rust `i18n.rs`、界面 `src/i18n/`、插件 `lib/i18n.js`），代码里写中文原文、按原文查译文 | 三处共用一套原文和词表格式，自己写的几百行够用；不给插件注入网页的部件多加依赖。见第 13 节和 `docs/I18N.md` |
| 插件 | 网页部件原生 JS + CSS（放在 Shadow DOM 里）；工具栏面板 React + affectUI，构建产物提交进仓库 | 网页部件会注入用户打开的每一个网页，不给每个网页多加一个 React；面板和桌面端共用组件和样式，插件文件夹拿来就能加载，不用再构建 |

外部工具一律作为独立程序通过子进程调用，Captae 不链接它们的代码。许可证上的意义见 `LICENSING.md`。

## 3. 进程和通信

```
浏览器插件 ──Native Messaging──> captae native-host ──HTTP 127.0.0.1──> 桌面端（Core）
AI 助手   ──MCP stdio────────> captae mcp --stdio ──HTTP 127.0.0.1──> 桌面端（Core）
                                        └── 桌面端没开时，在自己进程里起一个 Core
```

桌面端启动时在随机端口监听 127.0.0.1，把端口和随机 token 写进 `<数据目录>/control.json`（权限 0600）。命令行、MCP 进程、插件宿主读这个文件找到桌面端，请求都带 token。
这样 AI 助手发起的下载会出现在桌面端的下载列表里，用户看得到，也能暂停和取消；桌面端没开时 MCP 照样能用。只有退出时才删 `control.json`（关窗口、留在后台不算，14.9）。

自己起的 Core（命令行、桌面端没开时的 MCP）不恢复也不写 `queue.json`：不然它结束时会用自己的几个任务把桌面端保存的未完成任务覆盖掉。
代价是桌面端关着时用命令行或 AI 助手下的东西，不会出现在之后打开的桌面端下载列表里（文件照样进素材库，AI 调用记录也在）。

Native Messaging 宿主名是 `app.captae.bridge`，消息是 4 字节长度加 JSON，收发逻辑在 `captae-core/src/native_host.rs`。插件发的消息类型：
`hello`、`sniffed`、`download`、`share`、`open`（可带目的地：某条素材、某个任务、粘贴框）、`jobs`、`task`、`job`（暂停 / 继续 / 取消）、`check`（这个链接下载过没有）、
`probe`（标题、时长、封面、各清晰度大小、每一路画面的编码和码率）、`task-cancel`（取消「发给 AI」）、`recopy`（再复制一次，含关键帧）、
`login-begin` / `login-cookies`（在浏览器里登录，见 5.2；只转给开着的 Captae，不拉起它）。`hello` 带 `caps`（插件会做的事，现在只有 `login`）。宿主每条消息单独处理，「发给 AI」这种要跑一会儿的请求不会挡住进度查询。
失败的回复除了一句话的 `error`，还带错误码 `code` 和完整的 `fail`（见 4.2）。
一帧完整读出来、只是用不了（JSON 解析不了、超过 8 MB）时宿主回一条错误（`code` 是 `BAD_MESSAGE` / `MESSAGE_TOO_LARGE`，编号从原文里认，认不准就是 null）、接着读下一条，
不退出（原来整个宿主进程跟着退出，插件那边正在进行的事全断）；JSON 里孤立的代理项转义（`\ud83d` 后面没有低位）先换成 U+FFFD 再读。读帧本身出错、管道断了照旧退出（`read_frames`）。

**网页给的地址一律不读本机和内网**（2026-12-03，2026-10 安全扫描 F2、F4、F11）：插件经宿主交来的 `probe`、`download`、`share`、`subs` 里的地址是网页里写的，
网页不该能借 Captae 去读这台电脑上、内网里的东西（浏览器对网页有这层限制，Captae 是本机程序、不受它管）。所以不管桌面端还是服务器模式：
本机接口 `/v1/probe`、宿主自己读取信息（桌面端没开时）用带内网地址检查的客户端和工具箱（`Core::http_for(true)`、`toolbox_for(true)`），
`/v1/share`、`/v1/subs` 给请求打上 `web`，`download` 的任务按 `origin` 是 `extension`、`from_sniff` 认（`AddRequest::from_web`）。检查本身见 4.4：
交给 yt-dlp、ffmpeg 以后它们自己跟的跳转、自己下的字幕也查（本机过滤代理），直链用自己的下载器。
`copied` 只记一笔（`copied-link.json`），写明是内网、本机的地址不记；Captae 被拿到前面、系统剪贴板里确实还是这条链接时才问一句，问之前不读它（9.1）。

`Core` 有两种打开方式：`Core::open` / `open_with`（桌面端、命令行、手机端）和 `Core::open_server`（1.0 的服务器版）。服务器模式默认拦内网地址（所以直链不交给 aria2c），
别的都一样；设置里的 `blockInternal`（界面上没有开关）可以改这个默认值（4.4）。

桌面端一时忙（几个下载同时收尾、入库截图）时不要误报「Captae 关掉了」：宿主发现 `control.json` 里的桌面端进程还活着、只是 800 毫秒没回话时，再等 2 秒、4 秒各问一次（`Client::connect_patient`），
真没开（没有 `control.json`、进程不在）马上返回；插件交给 Captae 的请求最多等 120 秒（存网页、复刻整站放进素材库不受这个限制：桌面端先回话、后台挪文件，插件每秒再问，见第 8 节）。网页卡片连着 3 次、超过 3 秒连不上才说「Captae 关掉了」，之后放慢到 3 秒一次接着问、连上了自己接上，
Captae 关掉又打开（任务编号变了）时说「Captae 重新打开了」；面板没交出去时那一行写清楚原因（「Captae 一直没回话，可能已经收下了」），不悄悄回到「可以下载」。轮询只更新这一轮问到的任务。

宿主由浏览器启动（包装脚本 `exec` captae），启动时看父进程是哪个 `.app`（`getppid` + `proc_pidpath`，往上最多找 4 层，只跳过 shell、env 这类启动器），
认出是 16 家浏览器里的哪一家，`hello` 里带给桌面端，插件页和上手引导显示得准（Arc、Aside 不会被说成 Chrome）。
16 家：Chrome、Chrome Beta / Dev / Canary、Chrome for Testing、Chromium、Edge、Edge Beta / Dev / Canary、Brave、Vivaldi、Opera、Opera GX、Arc、Aside。

桌面端每次启动都会检查宿主清单，装了的浏览器（用户数据目录里有 `Local State`，或者 `/Applications`、`~/Applications` 里有这个 .app）才写，缺了或者指向的 `captae` 不对就重新写；
Opera 另外写 Chrome 的目录，Chrome for Testing 另外写 Chromium 的目录，Arc 写 `Arc/User Data/NativeMessagingHosts`。也可以手动运行 `captae install-native-host`。不支持 Firefox。

## 4. 下载

### 4.0 Captae Engine 和站点解析（`sites/`，1.0）

下载和处理靠的那一整套叫 **Captae Engine**：Captae 自己做的站点解析，加上 yt-dlp、FFmpeg、aria2、deno 这几个独立的程序（1.0 以前界面上叫「下载引擎」）。
说法上：说整体时叫 Captae Engine；说到具体是谁读不了时直接说 Captae 或那个网站；说某个程序自己的事时写它的名字（`docs/I18N.md` 8.1）。

- **一个链接交给谁读**：`ytdlp::probe_url`（读取任务、插件的清晰度菜单 `/v1/probe`、AI 助手、订阅、命令行都走它）只管缓存，读交给 `sites::probe`。
  每个站点一个模块，实现 `sites::Site`：`matches`（认不认这个链接，只看链接、不联网）、`probe`（读出信息；返回 None 表示「这条不归我」，接着问后面的）、
  `login`（不用 / 带上更好 / 一定要 Captae 里登录哪个网站）、`env`（只发普通请求 / 要能执行网页脚本）、`ready`（这台机器上现在读不读得了）。
  `sites::registry()` 是登记表，按先后问，第一个认这个链接又读得出来（或者明确读失败）的说了算：

  | 顺序 | 模块 | 认什么 | 登录 | 网页环境 | 怎么读 |
  |---|---|---|---|---|---|
  | 1 | `sites/channels.rs` | 微信视频号的链接 | 要腾讯元宝 | 不用 | 4.11。分享链接原样交给元宝，所以排在「理顺链接」之前（`Site::raw`） |
  | 2 | `sites/xiaohongshu.rs` | 小红书、rednote 的笔记和短链 | 要小红书 | 不用 | 4.10。图文读成图集；视频笔记、没有登录状态时说「不归我」 |
  | 3 | `sites/douyin/` | 抖音的视频、图集、合集、分享短链 | 不用 | 要 | 4.8。取详情（三条路）再换算；合集在 `douyin/list.rs` |
  | 4 | `sites/douyin/live.rs` | 抖音直播间 | 不用 | 不用 | 4.12「直播间」。各档直播流换算成 yt-dlp 的格式表 |
  | 5 | `sites/threads.rs` | Threads 的帖子 | 带上更好 | 不用 | 读帖子网页里带的数据，见下面 |
  | 6 | `sites/bilibili.rs` | 哔哩哔哩 | 带上更好 | 不用 | 自己不读，只在 yt-dlp 前后管分 P、合集（4.1）；直播间先看有没有开播，补上主播名字（4.12） |
  | 7 | `sites::YtDlp` | 其余所有 | 带上更好 | 不用 | `ytdlp::probe_generic`：yt-dlp `-J`，重试、换客户端、列条目、认直播都在里面 |

  视频号之后先拆跳转包装、理顺链接（`detect::unwrap_remote` / `canonical`），再问后面几个。交回 yt-dlp 以后读失败的，认这个链接的模块可以换个说法
  （`Site::retell`：小红书图文 yt-dlp 只会说「图片帖」，翻成「要登录」）。交给 yt-dlp 读的站点还能在它前后管三样：这个链接要不要当列表读、
  读到的单个视频属于哪个列表、给列表里各条起名字（B 站分 P 用，`keeps_playlist` / `playlist_of` / `name_entries`）。
  X 的图片地址（`pbs.twimg.com/media/<编号>?format=jpg&name=small`）路径里没有扩展名，`detect` 按 `format` 认成图片直接下（原来当成网页交给 yt-dlp，存成只有一帧的 mp4）；
  jpg、png 理顺时换成原图 `name=orig`，webp 没有这一档（404），留着原来的大小。
- **Threads**（2026-12-29 加，yt-dlp 没有它的提取器）：认 `threads.com`、`threads.net` 的 `/@用户名/post/<短编号>` 和 `/t/<短编号>`，个人主页不认。
  公开的帖子不登录就能读：帖子网页的几段 `<script type="application/json">` 里有整条帖子的数据，样子和 Instagram 的接口一样。请求要像浏览器打开网页
  （`Accept: text/html…` 加 `Sec-Fetch-Mode: navigate`），少一样也回 200，但网页里没有帖子数据。先不带登录状态读，读不到又有登录状态时再带上读一次。
  设置成从浏览器读登录状态（`--cookies-from-browser`）时只有 yt-dlp 拿得到，这里读不到（和小红书一样）：作者不公开的帖子要在 Captae 里登录 Threads（`threads.net` 会跳到 `threads.com`，登录表里两个域名算一个网站），或者用插件带上登录状态。
  只有图片的读成图集（4.10，每张取最大的一档，就是上传时的尺寸）；一个视频的当视频；几个视频、图片和视频混着的读成列表（每一项带 `item`，选中以后按序号再读），选中的图片按「单张图片」照原样存。
  视频用网页给的 mp4 直链（h264，声音在同一个文件里；帖子数据写明没有声音的除外），DASH 清单里没有更大的，只拿它的总时长。帖子自己没有图片和视频时，下它嵌的 Instagram 帖子的，再看引用的帖子的。
  跳到首页 `?error=invalid_post` 报「看不了」，跳到登录页报「要登录」。手机端不收图集，纯图片的帖子照旧报「图片帖」，混着的只列视频。
  真的读一遍：`CAPTAE_TEST_THREADS=1 cargo test -p captae-core threads::tests::real`。
- **加一个站点**：在 `sites/` 下加一个模块实现 `Site`，登记到 `registry()` 里 yt-dlp 的前面。站点解析编在 Captae 里，版本跟着 Captae（`sites::VERSION`），不单独更新。
  原来的路径 `captae_core::douyin`、`xiaohongshu`、`channels` 还在（从 `sites` 转出）。
- **设置里的 Captae Engine 卡**（`updater::parts(tools, 数据目录, 自动更新开没开)`）：五个组成部分（站点解析、yt-dlp、FFmpeg、aria2、deno）各自的版本、
  来源（`builtin` / `custom` / `managed` / `bundled` / `system`，`Toolbox::source_of`）、许可证名和版权人（照 `licenses/README.md`；aria2 在 macOS、Linux 上按 GPL-3.0-or-later）、找没找到；
  yt-dlp 另有上次查到的新版、正在装哪一版和下载进度（只看得到本进程在装的）、「新版没过、换回了哪一版」（`state.json` 的 `rolledBack`：装的时候自检没过或者用着出错退回时记，
  下次更新成功清掉；出了更新的一版以后不再提）。四个程序的版本同时读；yt-dlp 是自动更新装的或安装包自带的时不用运行它。
  `Toolbox::licenses_dir()` 是许可证全文装在哪个文件夹（各平台的位置见 `licenses/README.md`），「看许可证全文」打开它。

### 4.1 流程

每个任务的流程固定是：读取信息 → 选清晰度（只有 M3U8）→ 下载 → 格式后处理 → 把标题、封面写进文件（4.14）→ 入库前核对 → 放进素材库 → 预设里的后续步骤。

- **链接识别和改写**（`detect.rs`）：决定走 yt-dlp、aria2 还是 M3U8 引擎，规则和前端 `lib/detect.ts` 一致（前端只拿它做即时提示）。
  读取前先把几种链接改成真正能下的：B 站带语言前缀的地址（`/zh-Hans/video/…`）去掉前缀、Dropbox 分享页 `?dl=0` 改成 `?dl=1`、Wikimedia Commons 文件页改成直接给文件的地址、
  YouTube `/redirect?q=`、lnkd.in 这类跳转包装展开。
- **yt-dlp**：先用 `-J` 取信息（标题、时长、封面、可选格式），信息存成文件，下载时用 `--load-info-json` 免得再解析一次网页（存之前去掉里面带的 cookie 值）。
  进度用 `--progress-template` 输出成固定格式，最终路径用 `--print after_move:` 拿。每个任务的中间文件在保存位置下的 `.captae-tmp/<链接算出的 12 位>/`，暂停后继续还是同一个目录。
  读不到公开的 YouTube 视频时（先用 oEmbed 确认是公开的），换一组 player_client（`tv_simply,web_embedded`）自动再试一次；下载时偶发的 403 也一样。
  **成品先在中间目录里做，再由 Captae 挪进保存位置**（2026-12，安全扫描 F15）：yt-dlp 写到 `.captae-tmp/<12 位>/done/`，做完挪出去，名字有人占着就带上视频编号（「标题 [编号].mp4」）。
  原来让 yt-dlp 直接往保存位置写：碰到同名的旧文件它不下、直接给出那个文件，网页说个假时长，Captae 就当「只有试看」把它删了；先存 M4A 再存 MP3 时 yt-dlp 把前面那个当中间文件删掉。
  **ffmpeg 运行不了时**（2026-12-29，Windows 用户反馈）：yt-dlp 只警告一句、留下「标题.f137.mp4」「标题.f140.m4a」两个没合并的文件，退出码还是 0，打印的是没做出来的那个路径。
  所以下载前先试一次（`Toolbox::working_ffmpeg`：设置里的 → 安装包附带的 → PATH）；还是没合上的由 `ytdlp::join_parts` 合：有能用的 ffmpeg 用它，没有就用 `engine/remux.rs` 做成 MP4，MKV、WebM 做不了，报 `tool`、两个文件留着，重试时放回中间目录不重下。
  以前下过的直接用（任务记录里写一句「直接用了已有的文件」）：下之前先看素材库，同一个链接、时长对得上、格式一样、清晰度是这次要的那一档、文件还读得出来才算；光是文件名一样的不认，不动它、另存一份。
  清晰度怎么比（`ytdlp::wanted_side`、`queue::same_quality`，2026-12-24）：照这次选的，从 `-J` 的格式列表里算出该拿到的画面短边，和素材库记的宽高比。
  原来不比清晰度：先下了 1080p 再选 480p，任务写着「480p、完成」，给的还是那个 1080p；先下 480p 再要最高清晰度，也还是 480p。
  **点名要哪一路**（2026-12-30，用户想自己挑清晰度和格式，还要看大小、码率）：`ProbeInfo.streams`（`probe::streams_of`）列出 yt-dlp 读到的每一路画面：清晰度、格式、编码、码率、大小，码率和大小都算上要配的声音。
  清晰度、帧率（30 帧及以下算一样）、编码、格式、是不是 HDR、是不是 Premium 都一样的只留一路（先要普通下载的，再要码率高的）；带水印的（有不带的时候）、加密的、不带画面的不列。从高到低排，同一档里 H.264、H.265、AV1、VP9 的顺序，兼容性好的在前。
  选了哪一路，编号放在 `AddRequest.stream`，格式表达式是 `bv*[format_id="编号"]+声音`（引号不能省：yt-dlp 2026.10.26 把不带引号的纯数字当数值比，永远对不上），声音先找装得进这种格式的（WebM 找 webm，MP4 找 m4a），没有才用别的；VP9 只有 AAC 可配时列成 MP4，因为 WebM 装不下；`quality`、`format` 照样带着，下载时那一路没了就按它们挑最接近的，任务记录里说一句。
  编号只收字母、数字和 `. _ -`（`ytdlp::stream_id_ok`），不然能往表达式里夹带东西。素材库不记编码，所以点了名的不拿以前下过的顶替，总是重新下；中间目录也按编号分开。
  「WebM」原来排序写的是 `ext:webm`，yt-dlp 只拿它管画面，声音仍然挑 AAC，WebM 装不下，YouTube 上选「WebM · 最清晰」最后合不成；改成 `ext:webm:webm`，声音也挑 WebM 的。
  **同一个链接的两个任务不一起下**（`queue::twin_running`）：中间目录、信息文件都按链接算，一起下会互相拿走成品、报「没有这个文件」；后一个先排着，前一个下完再开始（录直播的、停在等人选的不算）。
- **播放列表和多视频帖子**：读到列表时用 `--flat-playlist` 拿条目，任务停在「等你选」（`choose: true` + `entries`），用户选好后每个条目一个任务（`choose_entries` 命令）。一次选了几个的，放进保存位置下面用列表名字起名的文件夹（`AddRequest.folder`，2026-12-30 群里提的）：只选一个、多视频帖子、AI 助手和命令行自己指定了保存位置的不放；同一个列表再选一次还是那个文件夹，已经有的不重新下。文件夹名最多 60 个字（`util::safe_dir_name`，Windows 整条路径有长度限制）。yt-dlp 的中间目录还在保存位置下面，下好了挪进去时才建文件夹，没下成、取消了不留空的。
  YouTube `watch?v=…&list=…` 默认只下这一个，详情里可以改成下整个列表；B 站分 P 视频也让用户选，`?p=` 的链接显示「第 2 P，共 5 P」。
- **视频旁边的那一串，整个下**（2026-12-30，微信群里问「一个视频链接下面有很多相关视频，能不能批量下」）：「相关视频」按合集、播放列表、YouTube 合辑、番剧的一季理解，网站随机推荐的那些不管。
  读单个视频时顺便认出它在哪一串里（`PlaylistRef`：地址、名字、一共几个），照旧只下这一个，另给一个「下载整个合集 / 列表」：任务行（`JobRow`）、任务详情、插件的清晰度菜单里都有，点了另加一个任务，读出来停在选条目。
  界面按地址分三种说法（`pages/downloads/model.ts` 的 `groupOf`，插件 `content.js` 的 `groupLabel` 和它一样）。选条目的列表最高 408px、自己滚，几十上百条时「下载 N 个」还在旁边。
  - **B 站**（`sites/bilibili.rs`）：yt-dlp 列合集、收藏夹、番剧只给编号（以前界面上是「第 1 个、第 2 个」）。读的时候加 `--write-pages`（桌面端、命令行、自己部署的服务器；手机上的 yt-dlp 不是单独的程序，还是只有编号），把它请求过的接口回复存到一个 0700 的临时目录，
    从里面补标题、封面和时长（回复里有才有），用完就删，不另外发请求（直接请求这几个接口会被 412 拦）。单个视频在哪个合集也是从它请求过的网页里看出来的（`season_of`）。
    选出来的一条自己又是分 P 视频时不再停下来问，各 P 全下（`AddRequest.all_parts`，`Core::choose` 填）；AI 助手加的不这样，免得一下子多出很多。
    UP 主的空间页没登录时常回 352、412，归到「要登录」：登录过的会自动带上登录状态再读一次。
  - **抖音**：合集翻到底（4.8）。作者主页读不了，直接说清楚换哪种办法。
  - **YouTube 合辑**（`list=RD…`）：单独的列表地址打不开（This playlist type is unviewable），要用 `watch?v=…&list=RD…` 打开。`RD` 后面正好是视频编号的自动改写成这样（`youtube_mix`），别的合辑要从里面的一个视频打开；没有尽头，只列前 100 个（`MAX_MIX`），不能订阅。
  - 没写 `?p=` 的分 P 视频同时在合集里时，只列分 P，不提合集。列表最多 500 条（`MAX_ENTRIES`）。
- **B 站完整下载按字节范围请求**（外部贡献 PR #7，2026-12-02 合并）：有的海外腾讯镜像 CDN 拒绝不带 `Range` 的媒体请求，回 HTTP 567（yt-dlp #17847）。
  `bilibili.com`、它的子域名和 `b23.tv`（按解析后的主机名认）完整下载时加 `--http-chunk-size 8388608`，8 MiB 一块，第一个请求就带 Range；
  只下一段、单张图片、录直播（直播流没有总长度，按块发 Range 可能录到一半就停）、调用方自己给了分块大小或 Range 头的不加。
  开着下载加速（aria2）时这类任务另加 `--downloader http:native`：B 站分开的音视频是普通 HTTPS 文件，`dash:native` 管不到；也就是说 B 站完整下载不走 aria2。
- **文件名**（`util::safe_name`）：三个平台都按 Windows 的规矩清理，最多 120 个字、同时不超过 150 字节（UTF-8，不切开一个字，和 yt-dlp 输出模板的 `%(title).150B` 一样）：
  ext4、APFS 单个文件名最多 255 字节，一个汉字 3 字节，原来只按字数截，中文长标题拼上「.语言.srt」在 Linux 上存不下（2026-11-28 发版前审查第 3 项）。
  剩下的 100 多字节留给后缀（`.zh-Hans.srt`、`.f137.mp4.part-Frag123`、同名时的「 (2)」）；前面那段可能是别的软件存的长文件名时，拼后缀用 `util::fit_name` 再截一次（整个不超过 240 字节），
  网站给的带扩展名的文件名用 `util::safe_file_name`（太长时截前面、留住扩展名）。
- **自定义文件名**（设置 `nameTemplate`，`naming.rs`，2026-12-30）：一行模板，`{title}` `{author}` `{date}` `{site}` `{id}` `{quality}` `{part}` 会换掉，`/` 分出子文件夹。空的是默认（只有标题），和没有这项设置时一样。
  - 名字由 Captae 起，不交给 yt-dlp 的 `-o`：yt-dlp 照旧在中间目录里按标题写，`ytdlp::place` 挪出来时换名字，旁边的字幕、封面图跟着放到一起。M3U8、视频号、图集的文件夹名用同一套。直链的名字是网站给的，不改。
  - 某一项没有时（没有作者、日期）去掉它和旁边的「 - 」、空括号；整段空的文件夹去掉；都空时用标题。值里的 `/ : ?` 这些换成全角的（和 yt-dlp 一样），所以不管标题、模板写什么都跑不出保存位置。
  - **分集名**（`sites::bilibili::part_of`，2026-12-30 群里反馈）：B 站分 P 的标题是「整套标题 p19 课本解读」，从后面截的话一套课每一集都剩同一个开头。
    所以标题超过 150 字节、又有分集名时，没自定义也由 Captae 起名（`naming::needed`）：截整套标题，中间放「… 」，留住「p19 课本解读」。标题不长的和原来一样。
    第几 P 看地址里的 `?p=`，没有就看视频编号 `BV…_p19`。`{part}` 是只要这一段，没有分集的视频用标题。
    界面上只有一行的标题（下载列表、侧栏、素材库卡片）也这样截（`parts/PartTitle.tsx`、`lib/partTitle.ts`）。
  - 太长时只截标题，编号、日期留着；文件夹名最多 80 字节。只下一段的时间接在最后。重名时照旧加「 [编号]」「 (2)」，名字里已经有编号的不再加一遍。
  - `{quality}` 是下完以后看文件实际多大写的（M3U8 是选的那一档），只有声音的文件是空的。高级参数里自己写了 `-o` / `-P` 的听他的。
  - 以前下过的直接用（`queue::same_download`）：自定义以后连子文件夹一起找，名字和模板算出来的一样才算。
  - 设置里的例子由 `apps/desktop/src/lib/fileName.ts` 照同一个规则算，两边用同一组例子核对（`naming_cases.json`）。
- **直链的文件名**（`aria2::filename_from`，2026-12-03，安全扫描 F5）：名字可以听服务器的（`Content-Disposition`），扩展名不听。
  是视频、声音、图片、字幕的扩展名照旧；别的换成按 Content-Type、再按地址认出来的那一种，都认不出用 `.bin`
  （原来服务器回 `filename="trailer.hta"`，下完点「播放」就是让系统拿它当程序开）。最后一段不像扩展名的（「My.Movie.2024」）整个留着、后面补上。
  少见、但确实是视频和声音的扩展名（f4v、rmvb、vob、m4b、mka、ape……，`detect.rs` 的 `VIDEO_RARE`、`AUDIO_RARE`）也照旧留着：换成 `.bin` 的话素材库里放不了、也不让交给系统打开。
  这两张表只用来认「这个文件是什么」，带这些扩展名的链接不因此算直链，照旧交给下载引擎去读。
- **aria2**：先发 HEAD 拿文件名和大小，再多线程下载；每秒存一次进度（`--auto-save-interval=1`），暂停（结束进程）后能接着下。多路被网站拒绝（403 / 429）时换成一路接着下。
  保存位置里已经有同名的文件时，只有这个任务自己上次下到一半的（开始前就记着这个文件、旁边还有 `.aria2` 标记，`aria2::download` 的 `own`）才接着写，别的一律换个名字：
  原来只看有没有 `.aria2`，同名的第二个任务会接着写第一个的半截文件，两个 aria2c 写同一个文件（0.5.0 发版前 Devin Linux N2，0.2.0 起就这样；本机复现脚本 `work/release-0.5.0/t_dup.py`）。
  关掉 Captae 再打开，恢复回来的任务没有视频信息、要重新 HEAD 一次：任务记着的文件旁边还有 `.aria2` 标记时，接着写这个文件，不换成网站给的文件名
  （保存位置里已经有下完的同名文件时，这次的半截叫「x (2).mp4」，换回网站的名字就会另取新名字从头下，0.5.0 发版前 Devin macOS R3 发现）。
  **半截交给谁接着下，看旁边的标记是谁写的**（`direct::own_mark`）：自带下载器（`engine/direct.rs`，socks 代理、服务器上拦内网时用它，4.4）的续传标记也叫 `<文件>.aria2`，
  内容是 JSON，aria2c 的是它自己的二进制格式。自带下载器留下的半截，后来条件变了、轮到 aria2c 时仍旧用自带下载器接着下：交给 aria2c 的话它读不了这个标记、直接报错退出，
  每次重试都失败（aria2 1.37 实测）。反过来，aria2c 的半截落到自带下载器手里是从头下。
  下完以后任务上写真实的文件大小（下载中的预估只增不减，YouTube 分段下载时 yt-dlp 中途的预估常常偏大好几倍）。
- **M3U8 引擎**：解析主列表和分段列表，8 路并发下分片，每片最多试 3 次，支持 AES-128 解密和带字节范围的初始化分片（边下边解密边写盘，内存里只有几百 KB；2026-12 安全扫描 F4，原来整段读进内存再解密一份），拼接后用 ffmpeg `-c copy` 封装成 MP4。
  临时分片放在 `<数据目录>/work/hls-<分段列表地址的 SHA-256 前 32 位>/`（`hls::work_dir`），目录里的 `owner.json` 记着是哪条列表（和声音那一路）的：
  关掉 Captae 再打开，是自己的目录、已经下好的分片接着用；没有记号、记的是别的链接的整个清空再用（`claim_work`）。
  0.5.0 及以前按 FNV-1a 哈希命名、目录里有 `NNNNN.seg` 就当成下好的，照着一条链接能构造出另一条同名的，把自己的分片混进别人的下载里（安全扫描 F13、F14）；旧名字的目录碰到就删。
  远端给的东西都有上限（F6）：列表正文 32 MB、一条地址 8 KB、一份列表 10 万段、主列表 1000 路、密钥 4 KB、初始化分片 64 MB、一个分段 512 MB，过了就报「这个 M3U8 列表大得不正常」；
  同一把密钥各段共用一份（原来每段各存一份密钥和地址，几 MB 的列表能要走几百 GB 内存）。主列表有多个清晰度时进入「选清晰度」，默认 6 秒后自动选最高。认得出 Widevine 加密的流（报 DRM）。
- **格式、清晰度、预设**（`Core::add`，2026-12-03，安全扫描 F1、F7、F9）：格式只收转换认得的那几种（`ffmpeg::target`）和「保持原格式」，
  清晰度只收 `1080p` / `1080` / `4K` / `800 kbps` / 「最高可用」这类，别的直接拒（原来 AI 助手传什么就原样拼进任务的格式那一栏）；
  AI 助手交来的任务（`origin` 是 `agent:<客户端>`）只能用用户许 AI 用的预设，查在这里、哪个工具进来的都管到（见第 7 节）。
- **队列**：设置里的「同时下载」控制后台任务。用户在界面上亲手开始的任务（粘贴链接、插件里点下载、点「马上开始」）不排队，临时多占一个名额；AI 助手、命令行、嗅探加进来的按顺序排。
  暂停、继续、上移、下移、取消都在 Core 里。未完成和最近完成的任务存在 `queue.json`（不存 cookie），重开后恢复：读取中的自动重读，下载中的变成暂停，等选条目的原样放回。

### 4.2 错误码（`errors.rs`）

yt-dlp、aria2、ffmpeg、HTTP 状态码、io、网络库的报错都先归类，任务里同时存原文（去掉终端颜色控制符，界面上能看、能复制）。失败详情 `fail` 的结构：
`code`、`message`（给人看的一句话，跟着界面语言）、`raw`（原文最后 12 行）、`action`（界面上的下一步按钮）、`next`（给 AI 看的下一步，只有英文）、`reason`（同一个错误码下的细分：`image_post` 图片帖、`radio` 电台流）、`brief`（去掉「可以用浏览器插件在网页里下」的短说法，插件里显示它）、`startsAt`（直播开始时间，只有 `live_upcoming` 有）、
`site`（说法里用的网站名字，「这个视频要登录芒果TV 才能看」和按钮「登录芒果TV」用同一个；认不出的网站不带，按钮退回主机名）。B 站在说法里也叫「哔哩哔哩」。

| code | 什么情况 | action |
|---|---|---|
| `need_login` | 年龄限制、会员、私密、付费内容只给试看片段 | `login` 登录这个网站 |
| `need_verify` | 机器人检测、Cloudflare 一类的验证、抖音的网页一直不给视频信息（4.8） | `verify` 在网页里确认 |
| `drm` | DRM 保护（含 YouTube 付费电影、Widevine 加密的 M3U8） | 无 |
| `geo` | 地区限制 | `retry` |
| `blocked` | 证书不对、被网络拦截、网站拒绝这个网络（418）；没有桌面端的机器上抖音怎么都不给视频信息（4.8） | `retry` |
| `unavailable` | 已删除、不存在、分享链接失效、直播没留录像 | 无 |
| `unsupported` | Captae 读不了这个网站（yt-dlp 没有它、或者跟不上网站改版）；图片帖 | `use_extension` 用浏览器插件在网页里下 |
| `no_media` | 网页里没有视频或音频 | 无 |
| `live_upcoming` / `live` | 直播还没开始 / 正在直播（含电台流） | `wait_live` / `record_live` 从现在开始录 |
| `rate_limited` | 429、请求太频繁 | `auto_retry`：15 分钟后、45 分钟后各自动重试一次 |
| `network` | 超时、断线、DNS | `retry` |
| `disk` | 磁盘满、没有写入权限 | `change_dir` |
| `tool` | 组件缺失或损坏 | `repair` |
| `unknown` | 其他 | `copy_error` |

插件、剪贴板提示、AI 助手（MCP）、命令行（`--json`）拿到的是同一套错误码。

### 4.3 附带的程序和自动更新

- **deno**：安装包附带官方的 deno（`Contents/MacOS/deno`），所有 yt-dlp 子进程都加 `--no-js-runtimes --js-runtimes deno:<路径>`。
  原因：从访达打开时 PATH 里只有系统目录，yt-dlp 找不到 JS 运行时，解不了 YouTube 的验证。找运行时的顺序：设置里指定的 → 安装包自带的 → PATH / Homebrew 的 deno、node、bun。
- **yt-dlp 用官方目录版**（`Contents/Resources/yt-dlp/`）：单文件版每次启动都把自己解压成新文件，macOS 每次都要重新做安全检查；目录版只在第一次。
  桌面端启动时在后台把各个外部工具先跑一次（预热），用户第一次下载不用等安全检查。yt-dlp 的查找顺序：设置里指定的 → 自动更新装的 → 安装包自带的 → PATH。
- **自动更新**（`updater.rs`，设置里可以关；这是 Captae Engine 里 yt-dlp 的，站点解析跟着 Captae 的版本走，Captae 自己的更新见第 15 节）：每天查一次 GitHub 官方 release（走 Captae 的代理设置）。有新版时：用编译进程序的 yt-dlp 官方公钥（钉死指纹）验证 `SHA2-256SUMS.sig` →
  核对 `yt-dlp_macos.zip` 的 SHA256 和签过名的清单一致 → 版本号只许数字和点 → 解压到 `<数据目录>/engines/yt-dlp/<版本>/` → 检查代码签名（没有就加本地签名）→
  自检（`--version` 对得上，再读一个固定的公开视频）→ 通过了才切换，保留上一个版本。新版在使用中出「组件 / 未知」错误时当场体检，确认是新版的问题就退回并记下坏版本（每日检查不再装它）。
  任何一步失败都只记进 `engines/yt-dlp/state.json`，继续用原来的版本。设置 › 关于里能看版本、上次检查时间，能手动「检查更新」。命令行 `captae update` / `captae engine` 也行。
- **根证书**：附带的 ffmpeg（静态构建，OpenSSL）找不到系统根证书，启动 ffmpeg、ffprobe、yt-dlp、aria2c 时设 `SSL_CERT_FILE=/etc/ssl/cert.pem`（macOS 自带的根证书包），照样校验证书。
- **aria2c 从源码编**（没有官方 macOS 构建）：`fetch-sidecars.sh` 和 Linux 版一样用官方源码包编 aria2 1.37.0，OpenSSL 3.5（`no-module`，legacy 提供者编进 libcrypto）、
  c-ares、zlib、Expat、SQLite 都编成静态库链进去，只动态依赖系统自带的库（libSystem、libc++、Security 框架）。按 `MACOS_MIN`（1.0 起是 12.3，见下；0.5.0 及以前是 12.0，官方 ffmpeg、deno 构建要求的系统）编，
  加 `-Werror=unguarded-availability`：用到比它新的系统函数时直接编译失败（c-ares 的 configure 因此不用 macOS 27 才有的 `pipe2`）。
  OpenSSL 的配置目录是 `/etc/ssl`，默认证书包就是 macOS 自带的 `/etc/ssl/cert.pem`，上一条的 `SSL_CERT_FILE` 也照样设。
  最低系统统一是 12.3（0.4.0–0.5.0 是 12.0；1.0 提到 12.3 的原因在 6.3：搜画面链接的 ONNX Runtime 静态库硬引用了 12.3 才有的 libc++ 符号）：Info.plist（`tauri.conf.json` 的 `bundle.macOS.minimumSystemVersion`，0.3.0 及以前是 Tauri 默认的 10.13）、`build-release.sh` 编 Rust 和 C 代码的
  `MACOSX_DEPLOYMENT_TARGET`（不设的话 cc 按 Xcode SDK 的版本编）、附带程序，`check-bundle.sh` 核对；它另外对着 `scripts/libcxx-availability.txt` 查程序硬引用的 libc++ 符号里有没有比最低系统新的（程序自己标的最低系统看不出预编译静态库带进来的这种问题）。
  **发 1.0 时要注意**：macOS 12.0–12.2 上装着 0.5.0 的人收到应用内更新以后会打不开（0.5.0 装更新之前不看系统版本）。
  以前（0.3.0 及以前）拷的是 Homebrew 的 aria2c 和它的动态库，踩过三个坑，都是因为 Homebrew 的东西只为打包那台电脑准备：
  - Homebrew 按打包那台电脑的系统版本编（要求 macOS 26、27），更早的系统上一启动就 `Symbol not found: _pipe2`（issue #3，macOS 15.7.8）。
    现在 `fetch-sidecars.sh` 和 `check-bundle.sh` 都检查包里每个程序和库要求的系统不高于 `MACOS_MIN`。
  - libcrypto 把 OpenSSL 模块目录写死在 Homebrew 里，aria2 1.37 一启动就加载 legacy 模块，加载不了直接退出（`OSSL_PROVIDER_load 'legacy' failed`）；当时随包带模块、用 `OPENSSL_MODULES` 指过去。
  - 根证书默认读 Homebrew 的 `cert.pem`，读不到就「unable to get local issuer certificate」。
- **aria2 的 User-Agent**：请求头里没有 User-Agent 时用和 Captae 自己的请求一样的 `net::UA`（像 Chrome）。读取信息（`aria2::head`）用的就是它，
  aria2 自己的 UA 有的网站直接 403，结果读取信息成功、下载却被拒（w3schools 的样片就是这样）。带了登录状态时用登录那边的 User-Agent。

### 4.4 代理和内网地址（`net.rs`）

设置里的代理模式：跟随系统（默认）/ 不用代理 / 手动填（`127.0.0.1:7890`、`http://…`、`socks5://…`、`socks5h://…`，可以带用户名密码）。跟随系统时自己读 `scutil --proxy`（缓存 30 秒），算出实际要用的代理，
Captae 自己的 HTTP 请求、aria2c（`--all-proxy`）、ffmpeg 和 yt-dlp（`http_proxy` 等环境变量 / `--proxy`）共用一份，认「忽略这些主机」。
系统开了 PAC 自动代理时按直连处理。改了马上生效。

**socks 代理**（2026-12-03 改）：reqwest 和 yt-dlp 认 socks，aria2c 和 ffmpeg 不认，把 `socks5://` 给它们只会报一句解析不了、然后直连，任务照样显示成功
（S3 实测：在机房 IP 的服务器上等于代理没生效还不报错）。现在：

| 哪条路 | socks 代理下怎么走 |
|---|---|
| Captae 自己的请求：读取信息、直链 HEAD、M3U8（列表、密钥、分段，含录直播）、图集、订阅、oEmbed | reqwest，经代理 |
| yt-dlp（读取、下载、字幕） | `--proxy`，经代理 |
| 直链（含视频号、电台流） | 不交给 aria2c，用自己的下载器（`engine/direct.rs`，Range 续传，文件够大时分几路），经代理；任务记录里说一句 |
| yt-dlp 的「用 aria2 加速」 | socks 时不开 |
| yt-dlp 交给 ffmpeg 去读网址的两步：只下一段（`--download-sections`）、录 M3U8 / RTMP 的直播 | 不开始，报「…这一步不支持 socks 代理，换成 http 代理再试」（`reason: socks_proxy`） |
| 命令行样片里 ffmpeg / ffprobe 直接读网址的那一步（`sample.rs` 的 `ffmpeg_cut`） | 同上，报错 |
| ffmpeg 的其余用法（封装、转换、截图、嵌字幕、整理录到的直播） | 读的都是本机文件，和代理无关 |

没管到的：yt-dlp 自己决定用 ffmpeg 下的少数格式（比如某些网站的 `mms`、`rtsp` 点播流）。yt-dlp 会把代理交给 ffmpeg，ffmpeg 不认 socks 就直连，这一种 Captae 事先认不出。
`proxy_status`（`net::status`）如实说：`socks`、`through.captae` / `ytdlp` / `direct`（`directBy` 是 `aria2` 还是 `builtin`）/ `ffmpeg`（socks 时是 false）；旧的 `aria2` 字段留着。
设置界面还没用上这几项（合并时接）。

**代理密码不露出来**：`status` 和 `captae status` 里的代理地址把密码换成 `***`（`net::redact`）；用过的代理密码记在进程里，任务记录（`Job::log`）和错误原文（`Failure::new`）进去之前
把它们抹掉（`net::scrub`，原样的和百分号解码以后的都认）：yt-dlp、aria2c 连不上代理时会把整条代理地址打出来。交给 reqwest、yt-dlp 的是原样的地址，不然登录不了代理。
代理地址不进日志。

**内网地址检查**（2026-12-03 加，安全扫描 F4、F11；S3 实测容器里只听 127.0.0.1 的服务被读到并入了库）。什么算内网（`is_internal_ip`、`is_internal_host`）：
回环、私网、链路本地（含 169.254.169.254 这类云平台的元数据地址）、运营商级 NAT 的 100.64/10（阿里云的元数据地址在里面）、192.0.0.0/24、0/8、多播和保留段，
IPv6 的回环、唯一本地、链路本地、站点本地，里面包着 IPv4 的 IPv6（映射、兼容、NAT64、6to4）按包着的那个算；网址里十进制、十六进制、缺段写法的 IP 先理成点分的；
`localhost`、`.local`、`.internal`、`.lan`、`.home.arpa`、不带点的名字。198.18.0.0/15 不算：Surge、Clash 的增强模式把所有域名都解析成这一段的假地址。
IPv6 的 fc00::/18 同理不算：sing-box 的假地址模式给 IPv6 用的是这一段（它文档以前的示例写法，现成的配置大多照抄），域名解析出来有一个内网地址就整个拦，
只放过 IPv4 那一段的话开着它的人每个域名都被拦下。真在用的唯一本地地址在 fd00::/8，照旧算内网。

- **谁拦**：桌面端默认不拦（有人就是用它下自己 NAS、路由器上的文件），服务器模式默认拦；`settings.json` 里的 `blockInternal`（true / false）可以改，设置界面不加这个开关。
  网页给的地址（浏览器插件那条路）不管哪种模式都拦（第 3 节）。主人自己在设置里填的地址（「AI 模型」的接口，常常就是本机的 Ollama）不拦（`Core::http_trusted`）。
- **Captae 自己的请求**用带检查的客户端（`build_guarded`，`Core::http()` 在要拦时给的就是它）。两层：
  写明内网 IP、内网名字的地址，由排在最前面的一条代理规则指到一个不存在的代理上、解析这个名字时报 `Blocked`，连接不会发生（reqwest 每建一条连接都问一遍代理规则，
  **跳转以后的地址、M3U8 列表里写的地址**都过这一条）；本机解析域名时用自己的解析器，解析出来有一个内网地址就报 `Blocked`、不把地址交出去
  （解析和连接用的是同一份结果，**域名解析到内网**、DNS 重绑定都拦得到）。被拦的请求归成 `unavailable` + `reason: internal_address`，说「这个地址在这台机器上或内网里，Captae 不读这类地址」。
- **交给外部程序之前**（`guard_url` → `check_url`）：任务开始、`aria2::download`、读取信息（查在缓存前面）、按网址下字幕、订阅读列表、样片里 ffmpeg 读网址。只许 http / https，主机是内网的不许，
  不经代理时先解析一次、解析出内网地址不许。
- **外部程序自己去连的，从本机过滤代理出网**（`net/gate.rs`，2026-12，安全扫描 F1、F7、F14）：`guard_url` 只查得到交给外部程序的那一条地址，它们自己跟着跳转走、
  自己下网页里写的字幕和列表、自己再解析一次域名，网页拿一个 302 就能让它们去读本机和内网。要拦内网时 yt-dlp（和它启动的 ffmpeg、aria2c）、Captae 自己起的 ffmpeg 都带着
  `http://captae:<口令>@127.0.0.1:<端口>` 这个代理：每条连接都查，域名在这里解析，连的就是查过的那几个地址。TLS 还是外部程序和网站之间的，这里只搬字节。
  口令是随机的、只放在子进程的环境变量里；起不来时给一个没人听的地址，宁可报错也不放行。用户自己的 http、socks5、socks5h 代理接在它后面。
  被拦的照样报「这个地址在这台机器上或内网里」（代理回的状态说明里有记号，`errors` 认得）。实测 7 种往内网引的网页都拦住，YouTube、B 站等照常、用时一样。
- **直链**：要拦内网的任务（服务器模式的全部、插件交来的）不交给 aria2c，用自己的下载器，每一路、每一次跳转都查。
- **跳转包装的链接**（YouTube `/redirect?q=` 一类）拆到拆不动为止再查，查的和真去读的是同一条（原来只拆 3 层就查，套 4 层就绕过去）。
  网页、播放列表里写的地址只认 http / https，交给 yt-dlp 时前面一律加 `--`（以 `-` 开头的地址不会变成选项）。
- **还拦不住的，和怎么缓解**：
  - 用户的代理是 `https://`、`socks4` 时过滤代理接不上，外部程序照旧直接用用户的代理，只剩交给它之前那一次检查。
  - 走 http 代理、`socks5h` 时域名由代理那头解析，Captae 看不到真地址，只拦得到写明的内网 IP 和内网名字。
  - ffmpeg 读 `rtmp`、`rtsp` 不经过 http 代理。网页里写的这类地址不收（只认 http / https），剩下的是 yt-dlp 自己决定用它们的少数网站。
  - 服务器放在公网上、内网里又有不设防的服务时，仍然建议在网络那一层再挡一道（`docs/DEPLOY.md` 2.4 的出口代理）。
- 给别的模块用的函数见文件开头；调试版另有测试用的域名表（`CAPTAE_TEST_DNS`，第 11 节）。

### 4.5 入库前核对和试看片段

- **入库前核对**：下完先用 ffprobe 核对：读不了、视频和图片没有宽高、声音没有音轨 → 报 `no_media`「下载到的文件不是视频或音频（可能是网页），没有保存」，删掉文件、不入库
  （以前 Giphy、Dropbox 分享页会把网页当成视频存下来）。yt-dlp 选中的是单张图片时照原样存进「图片」文件夹。直链先发 HEAD，回来是网页的改走 yt-dlp；
  不是媒体的直链（PDF、压缩包、JSON……）读文件开头 64 字节认出来，直接说清楚。ffprobe 不在时不拦，照旧入库，不会因为工具坏了删用户的文件。
- **试看片段**：会员 / 付费内容没登录时只给试看片段（芒果 TV、网易云 VIP、喜马拉雅付费书……）。读取时认得出的直接报 `need_login`（「完整版要登录开了会员的账号」），不下载；
  下完才发现的（只对 yt-dlp、跳过直播：网页说的时长 ≥ 60 秒，文件不到 60%、而且短了 30 秒以上）也算失败，试看片段不入库。

### 4.6 直播

读取时认出正在直播（含没有 `live_status` 的直播流和电台流）报 `live`，用户点「从现在开始录」才录。录制中不给暂停，点「停止并保存」把录到的部分整理成能播放的文件放进素材库：
- yt-dlp：录直播交给 ffmpeg，停的时候只给 yt-dlp 发 SIGINT，让它自己收尾（ffmpeg 写完文件、yt-dlp 照常整理）；120 秒没收好尾就结束进程树，Captae 自己用 `ffmpeg -c copy` 整理中间目录里录到的文件。
  画面和声音分两路时 yt-dlp 不做「TS 转 MP4」，录完看一下容器，是 TS 就整理成同名的 MP4。
- M3U8 引擎：每隔一段时长重读列表，新分段接在后面；只在两段之间停，写进文件的都是完整的分段。
- aria2（电台流）：一个连接、不用磁盘缓存，停的时候发 SIGINT，整理成带文件头、时长准确的 `.mp3` / `.m4a`。
- yt-dlp（ffmpeg）和 M3U8 引擎都从列表里最新的 3 段接起，文件比界面上的「已录」多两三段。录到东西以后网络断了，录到的照样整理入库；录制中 Captae 被退出，下次打开时整理好、提示一次。
- 「取消」会删掉录到的东西（要确认）。
- **三处都能「停止并保存」**：桌面端下载页；插件网页上的卡片（录制中写「正在录制 · 已录 12:34」，主按钮「停止并保存」，「取消录制」先在卡片里问一句）；工具栏面板（那一行同样，按钮在第二行）。
  从网页卡片开始录的直播（直播的 M3U8 本来不在嗅探列表里），面板里会补上一行。卡片上点「从现在开始录」时，先把 Captae 里那条「这是正在进行的直播」失败任务去掉（和桌面端一样，不留两条）。
- **最多录多久**：`AddRequest.record_max_secs`，录满了自动「停止并保存」（调度器每秒看一次），任务记录写「录满设定的 10 分钟，自动停止」，桌面端录制行的小字写「录满 10 分钟自动停止」（没有对应的设置）。
  AI 助手 `download` 的 `max_minutes`：不填按 10 分钟，最多 180 分钟（超过报 `BAD_ARGS`），结果里多一个 `recording: {seconds, max_seconds, note}`。命令行 `--max-minutes N` 不套用这两个数，不写就一直录。
- **命令行两段式 Ctrl-C**（`download --record-live`）：录制中第一次 Ctrl-C =「停止并保存」（本进程的 Core 直接停；交给了桌面端的，找到这次新加的、来自命令行、正在录的那条发 stop），保存完打印文件在哪、正常退出；
  第二次直接退出：结束外部程序，没整理的原始数据留在原处，打印在哪、说明 7 天后自动删。录制中被 SIGTERM、SIGHUP 结束也一样（留下、记下、说明）。
- **没整理的原始数据保留 7 天**（`recordings.rs`）：桌面端、命令行、桌面端没开时 MCP 自己起的 Core，启动时都清一次，删「最后一次写入」在 7 天以前的：`<数据目录>/work/hls-rec-*`，
  以及命令行退出时记进 `<数据目录>/work/recordings-left.json` 的 yt-dlp 中间目录（保存位置下的 `.captae-tmp/<…>`，保存位置可以是任何文件夹，所以要记下来）。
  不删：queue.json 里记着的（桌面端等下次打开整理的录制，不管多旧）；queue.json 读不懂时（可能正写到一半）这次什么都不删；电台流（aria2 直接写在保存位置、名字就是最后的文件名、本身能播放）不删也不记。
- **直播不算「下载过了」**：录下来的素材在素材库里标成直播录像（`assets.live = 1`，从它转换、剪辑出来的跟着），按链接查重（`Library::find_by_url`）时跳过：
  直播频道的链接每次录到的是不同的内容。插件按钮、清晰度菜单、工具栏面板、「发给 AI」找现成素材都走这一处；普通视频照旧。

### 4.7 结束进程树、取消和半成品

- 所有外部程序都经 `tools::spawn` / `tools::output` 启动，登记在一张表里（`tools::Proc`）。超时、暂停、取消时结束整棵进程树（`kill_tree`：先逐个 SIGSTOP 再 SIGKILL，
  跳过自己和 1 号进程，只在子进程还没被回收时动手，不会误杀重用的进程号），yt-dlp 启动的 ffmpeg 不会留在后台。桌面端退出（包括 ⌘Q，以及收到 SIGTERM、SIGHUP、SIGINT）时 `kill_all` 结束全部；
  命令行收到这几个信号时也一样。
- 后台任务（转换、剪辑、拼接、字幕、预设、发给 AI）可以取消（`task_cancel`）。写了一半的输出文件挂在 `tasks::Partial` 上，取消、出错、退出时删掉，做完才留下；
  数据目录 `work/` 里的中间文件（`subs-`、`share-subs-`、`whisper-`、`burn-`、`preset-` 开头的）做完、出错、取消都删，开始任务前再清一遍一天以前的残留。
- 取消下载任务时删掉下到一半的文件和中间目录；已经进了素材库的文件（任务后面还在跑预设步骤时）不删。下载的断点续传文件、录直播的原始数据在退出时不删，下次接着用。
  移除没下完的任务（失败的）也删；列表里还有同一个链接的任务时不删（中间目录按链接算，可能是它的，比如失败卡片上点「从现在开始录」刚加的那个）。下完的只是从列表里拿掉。

### 4.8 抖音：取详情（三条路）再换算（`sites/douyin/`、`webpage.rs`、`webpage/cdp.rs`、桌面端 `page_reader.rs`）

yt-dlp（2026.11.23）的抖音提取器只带视频编号去请求 `/aweme/v1/web/aweme/detail/`，抖音要网页自己算的签名参数，不带就回 403、模拟 Safari 时 504，
cookies 多新、登没登录都一样（源码里写着 TODO）。这个接口的回复里有各档清晰度的 mp4 直链（h264 / h265 + aac，不带 Referer 也能下），所以抖音由 Captae 自己读，分两层：
**取详情**（`detail.rs`，拿到这个接口的回复原文）和**换算**（`convert.rs`，回复换成 yt-dlp 的信息 JSON 或图集）。三条路拿到的是同一个接口的回复，换算只有一份。

- **什么时候归这里读**：链接是抖音的视频（`douyin.com/video/<id>`、`iesdouyin.com/share/video/<id>`、`?modal_id=<id>`）、图集（`/note/<id>`、`share/note/`、`share/slides/`）
  或分享短链（`v.douyin.com`，先跟一次跳转），而且这台机器上有任何一种取详情的办法（`detail::ways`，`douyin::handles` 也是看它）。
  一种都没有（手机端；没有 deno 也没配浏览器的命令行）时照旧交给 yt-dlp。直播间另有一个模块（4.12 末尾），不用这几种办法；分享短链落到直播间的，在哪台机器上都转给它。
- **取详情按这台机器上有什么依次试**（1.0，验证见 `work/1.0/spikes/s5/RESULT.md`）：

  | | 什么时候用 | 做法 | 量到的 |
  |---|---|---|---|
  | 隐藏网页 `Via::Page` | 桌面端（登记了 `webpage::reader()`）。有它就先用它；开 3 次都没拿到（被拦的那一阵）而有 deno 时，退到下一行再试一次，它也不行照旧报「要验证」（`or_signed`，2026-12-03 实测：同一时刻网页被拦、直接请求读到） | 在看不见的 webview 里打开视频页，接住网页自己请求到的详情（下面几条） | 一般 2–4 秒 |
  | deno 签名 `Via::Signed` | 没有桌面端、有 deno（命令行、MCP 自己起的进程、服务器） | `sign.rs`，见下 | 热的时候 1–2 秒，第一次约 4–6 秒 |
  | 无界面浏览器 `Via::Browser` | 上一条连着失败（两次），而且设了环境变量 `CAPTAE_BROWSER` | `webpage/cdp.rs`，见下 | 热 2 秒左右，空缓存 5–16 秒；浏览器读取时占 600–900 MB 内存 |

  后两条都不行：报 `blocked`「抖音没给出视频信息。这台机器上读抖音要 Captae 桌面端，或者带浏览器的服务器镜像」（配了浏览器也不行时说「过一会儿再试」），
  并用搜索引擎爬虫的 User-Agent 请求一次视频页，从 `ld+json` 里读出标题、作者、封面、时长放进 `Failure.known`（`crawler.rs`；这份网页里没有视频地址，只能让失败的任务有标题和封面，
  队列读取那一步把它写到任务上）。
- **deno 签名**（`sign.rs`、`sign_env.js`）：
  1. 请求 `https://www.douyin.com/light/<编号>`（嵌入用的网页，不用过脚本验证），回复头里发 `ttwid`、`UIFID_TEMP` 等访客 cookie。这是没登录的访客标识，不是账号。
     按出口（代理设置算出的 12 位）存 1 小时，在内存和 `<数据目录>/cache/douyin/visitor-<出口>.json` 里；用着失败就重取。
  2. 抖音网页里的 `security-secsdk/runtime_bundler_<项目号>.js` 会给每个请求加 `timestamp` 和 `x-secsdk-web-signature`。**它是抖音的代码，运行时现取、不进仓库**：
     地址从 light 页的 HTML 里找（`find_script`，找不到用写死的默认地址；只认 https 的普通主机名），存 2 小时（它的 `Cache-Control` 就是 2 小时），在内存和 `cache/douyin/secsdk-runtime.json` 里。
     另起一个 deno 进程执行它：`deno run --no-prompt --no-config --no-lock --no-npm --no-remote --ext=js -`，**不给任何权限**（不能联网、读写文件、读环境变量、起进程、取远程模块），
     脚本和假的浏览器环境（`sign_env.js`，Captae 自己写的：window / document / navigator / 只记账不联网的 XMLHttpRequest）从标准输入喂进去，最多 15 秒。
     不读脚本里的算法，只看它往详情请求的地址后面加了什么；交回来的地址只认「原来那个接口、原来的参数一个没变、另外多了签名」的（`same_request_signed`）。
     假环境里脚本要了而没有的项记在结果的 `missing` 里，签不出来时写进日志，抖音改了脚本以后照它来改 `sign_env.js`。
     `Deno` 这个全局对象留着（拿掉以后 deno 2.9.8 自己的内部代码会出错）；脚本里没人接的 Promise 出错、定时器里抛的错照浏览器的来，不让进程退出。
     只认 deno：node、bun、QuickJS 没法不给权限。
  3. 带着签好的地址、访客 cookie、脚本写的 `x-web-secsdk-uid`、请求头 `uifid`，请求详情接口。参数表（`sign::params`）是 2026-12-03 从真网页的请求里抄的，和 User-Agent、假环境里的 navigator 是同一套（Linux 上的 Chrome）。
  - 一次不行就把访客 cookie 和脚本都重取、再来一次；两次都不行才算这一路失败。
  - 靠的是抖音今天的校验方式：详情接口现在不要 `a_bogus`（带了假环境里算的反而回空），要 `uifid` 和 `x-secsdk-web-signature`。哪天变了这一路就不行，所以后面留着浏览器那一路。
  - 没测到的：访客 cookie 和签名能用多久、同一个出口一天读几百上千次会不会被限、机房 IP 和大陆出口（只在印尼的出口上测过）。
- **无界面浏览器**（`webpage/cdp.rs`，`webpage::Reader` 的另一种实现）：浏览器程序由环境变量 `CAPTAE_BROWSER` 指（`chromium-headless-shell` / `chrome-headless-shell`，或者完整的 Chromium / Chrome，
  后者加 `--headless=new`），没设就没有这一路；带浏览器的服务器镜像是第 3 阶段的事。读一次起一个、读完就关，数据目录是 `<数据目录>/cache/headless`（Captae 自己的，不是用户的浏览器），同一时间只读一个网页。
  回复正文直接从调试接口（CDP）的 Network 域拿，不往页面里挂脚本。两处必须改的：User-Agent 里的 `HeadlessChrome` 换成 `Chrome`、加 `--disable-blink-features=AutomationControlled`，不改时详情请求全是 403。
  不让网页加载 `*bdms*`（`Network.setBlockedURLs`）：网页的详情请求就不带 a_bogus，S5 实测照常开网页有两段时间几乎全被拦，挡掉以后同一时段 29/29。
  调试接口走本机回环上的 WebSocket，只用到连上、发文本、收文本，自己写了最小的一份，没加依赖。被拦 3 次重开、最多开 3 次、每次最多等 20 秒，和桌面端一样；都不行报 `blocked`（没处验证）。
- **看不见的网页**（桌面端 `page_reader.rs`）：单独一个从不显示的窗口，一块 webview，和登录窗口的网站那块同一份存储（登录过、验证过的状态都在）、同样的 User-Agent 和拦截规则，什么命令都不能调。
  打开 `https://www.douyin.com/video/<id>`，页面一开始挂的脚本（`webpage::init_script`）包住 fetch 和 XHR，接住详情接口的回应，跳到 `https://captae-page.invalid/r?u=<接口地址>#<回应 base64url>`，
  桌面端在导航检查里认出这个地址、拦下（网页不动），取出回应。页面不能调 Tauri 命令，所以用跳转把内容交出来；`.invalid` 永远不会真的打开。
- **图集也打开 `/video/<编号>`**（1.0 改的）：`/note/<编号>` 的数据是服务器直接写在网页里的，网页根本不请求详情接口；用视频页的地址打开时网页先请求详情（回复里带 `images`），然后自己跳去 `/note/`。
  2026-12-03 两边都实测过：Chromium 里（S5），和藏着窗口的开发版桌面端里（WKWebView）。后者用两条公开图集，打开 `/note/` 各开 3 次、等满 20 秒，一次详情请求都没有，报 `need_verify`；
  改成 `/video/` 以后两条都是第一次开网页就读到。也就是 0.5.0 的抖音图集在桌面端其实读不到（当时只用本机的假数据测过）。
- **出不了声**：Tauri 不让关自动播放（wry 默认开着），这块 webview 两层静音：脚本把 `HTMLMediaElement` 的 `muted` 锁成 true、`AudioContext` 一建好就挂起；
  macOS 12 起再用 WKWebView 的 `setAllMediaPlaybackSuspended:` 把媒体播放整个停住，Windows 用 WebView2 的 `IsMuted`，Linux 用 WebKitGTK 的 `is-muted`，每次开始载入都再来一次。
  实测（本机测试页每秒都试着取消静音、重新播放）：媒体一直是静音、停住的，WebAudio 一直是 suspended。后台不限流（`background_throttling` Disabled，macOS 14 起生效），窗口从不显示网页也照常跑。
- **一次只读一个网页**，读完先在页面里执行 `webpage::STOP_SCRIPT`（不再往外交）、换成空白页，等空白页载入完才读下一个：网页排着要交的回应也是跳转，会顶掉紧接着发的导航（实测过）。
  窗口建好以后留到退出 Captae（macOS 上 wry 销毁 webview 会泄漏一块，见 5.1「关窗先卸掉网页」）。
- **被抖音拦下**：网页自己的详情请求有时回 `Blocked by ArgusSecurityPlugin Sign Invalid`（网页改播推荐流）。同一个网页里被拦 3 次就不等了，重新打开，最多开 3 次，每次最多等 20 秒；
  都不行报 `need_verify`（在登录窗口里打开一次抖音网页，读取用的是同一份存储）。实测读一次一般 2–4 秒；离屏连开 8 次被拦 3 次，重开一次都拿到了。
  桌面端的隐藏网页要不要也挡掉 `bdms`（同一个回复，挡掉以后在 Chromium 里不再被拦）没试：WKWebView 这边要改拦截规则，留到后面。
- **换成 yt-dlp 的信息 JSON**（`convert::to_info`）：格式表照 yt-dlp `_parse_aweme_video_app`：每档 `bit_rate` 一个格式，h265 照标，字节自家的 bytevc2（h266）不要，
  带水印的 `download_addr`（720×720 方块）不要；镜像地址先用 CDN 的。码率比最好的 h264 还低的 h265 也不要：抖音的 2160p、1440p 多半是低码率 h265（4K 只有 2.4 Mbps，1080p 的 h264 有 5.8 Mbps），
  存成 MP4 时又优先 h264，留着的话清晰度菜单最前面是「2160p」、选了下到的却是 1080p。格式只带 `Referer`，User-Agent 交给 yt-dlp（带登录状态时它按 `--impersonate` / `--user-agent` 定）。
  标题取简介里第一个话题（#）、@人 之前的部分，完整的放进简介。之后选清晰度、下载、转格式、入库都照旧走 `--load-info-json`。详情说视频没了（`aweme_detail` 是 null）报 `unavailable`；图集走 `to_gallery`（4.10）。
- **只有画面的那一份**（2026-12-29 实测）：一分钟以上的视频，抖音每档清晰度给两份，`format` 是 `mp4` 的带声音，是 `dash` 的只有画面（档名 `gear_name` 一样），声音单独在 `bit_rate_audio`。
  请求里的 `support_dash` 写 0 还是 1 都一样给。带声音的够清晰就不要 `dash` 的；只有 `dash` 才有的清晰度标成没声音，配上单独的声音让 yt-dlp 合（`convert::drop_silent`）。
- **只要声音**（2026-12-30 实测）：有单独的声音就只下它（`ba`），所以 `to_info` 一直留着 `bit_rate_audio`，下视频时选中的那一档自己带声音，yt-dlp 不会再配它。13 分钟的视频 1080p 是 217 MB，单独的声音 19 MB（194k）；
  一两分钟的只有 50k 左右，和 1080p 里的那条差不多。一分钟以内的多半没有单独的声音，从 `normal_540_0`、`normal_720_0` 里抽（128k 的普通 AAC），不拿最大的 1080p（声音只有五六十 k）。选择器在 `ytdlp::format_selector`。
- **1080p 的声音是 HE-AAC v2**（同一天看了 20 条）：1080p h264 那档的声音多半是 HE-AAC v2（22050 Hz 单声道加参数立体声），`normal_720_0`、`normal_540_0` 是普通 AAC。声音在文件里，和用户说的「只有 1080p 没声音，转换一下就有了」对得上，
  但没查到具体是哪个播放器、剪辑软件放不出来：Windows 自带的解码器（Media Foundation）解得出，响度和普通 AAC 一样。经 yt-dlp 下的（哪个网站都算；HLS、直链、aria2 不走这一步），存成 MP4 / M4A / MOV / MKV 的，
  放进保存位置之前画面照搬、只把声音转成普通 AAC 192k（`ytdlp::download` 里的 `ffmpeg::plain_aac`，看第一条音轨），选了「保持原格式」的不动；
  素材库里「转为 MP4」遇到画面不用重编的也只换声音，以前下好的抖音 1080p 转一次就好。
- **信息过期**：直链几小时后失效，下载前信息超过 30 分钟（排队、暂停久了）时 yt-dlp 自己重新解析会失败，所以抖音的任务这时重新读一次（`queue.rs` 下载那一步，走同一个入口，哪条路都行）。
- **测试**：签名那一路用本机的假抖音和假签名脚本测整条流程（`sign.rs`、`detail.rs` 的测试：访客 cookie 和脚本各取几次、失败重取、默认地址、假脚本试着读文件 / 读环境变量 / 联网都被拒绝），
  这台机器上没有 deno 时这几个测试跳过。调试版的开关 `CAPTAE_TEST_DOUYIN_ORIGIN=http://127.0.0.1:端口` 把抖音网页改到本机的测试服务上（只认 127.0.0.1）。
  真链接（2026-12-03，印尼的出口，不登录）：命令行在 macOS 和 Ubuntu 22.04 容器里读 8 条公开视频、2 条图集并各下 10 秒，结果在 `work/1.0/p1/b/RESULT.md`。
- Windows、Linux 的隐藏网页编译通过，没在真系统上跑过：网页那块用登录存储的目录（`<数据目录>/login-store`），设置和登录窗口那块一样（WebView2 同一个用户数据目录的几块 webview 设置必须一致）。

**合集**（`list.rs`，2026-12-30）：`/collection/<编号>`、`/mix/detail/<编号>`、`iesdouyin.com/share/mix/detail/<编号>` 和落到它们的短链。用取详情的同一套 deno 签名请求 `/aweme/v1/web/mix/aweme/`，
一页最多 15 条，不登录能翻到底（真机上 210 条全列出来）；翻到一半读不到时把已经读到的列出来，下载记录里说一句。没有 deno 的机器上不归这里读。单个视频的详情里有 `mix_info`，从那里认出它在哪个合集。
作者主页（`/user/<编号>`）的接口 `/aweme/v1/web/aweme/post/` 用这套签名回空：网页自己的请求还带另一个签名 `a_bogus`，不登录也只给最新的二十来条。没有去做，直接报「列不出作品」，说可以粘合集链接或者一次粘好几个视频链接。

### 4.9 只下一段（GitHub issue #4，2026-11-29）

`AddRequest.section = {start, end?, precise}`（秒；`model::Section`，解析「1:23」「1:23-4:56」、核对、`label()`「1:23–4:56」、`ytdlp()`「*83-296」都在这里）。三个入口：
桌面端输入框「+」›「只下一段…」（affectUI `Popover` + `TextField` + `Switch`，选了以后输入框右边出现「只下 1:23–4:56」按钮，点它改或「改回整个下载」；加完任务清掉；剪贴板提示卡的「下载」不带）、
AI 助手 `download` 的 `start` / `end` / `precise`（秒或「1:23」，错的报 `BAD_ARGS`；结果里多一个 `section`）、命令行 `download --section 1:23-4:56 [--precise]`（转成同样的三个参数）。
平台视频页的链接自己带开始时间（YouTube 的 `t=` / `start=`：83、83s、1m23s；B 站的 `t=83.5`；网址末尾的 `#t=`，`lib/detect.ts` 的 `linkTime`；
直链、M3U8 上的 `t=` 常是时间戳、`start=` 常是字节偏移，不认；超过一天的也不认）时，输入框下面写「链接从 1:23 开始 · 只下这一段」，
点了打开同一个弹层，开始填这个时间点、结束填往后 60 秒（2026-11-30，参考 sdown）；不点就照旧下整个。

- **核对**：`Core::add` 拒绝结束早于开始、从 0 到结尾（就是整个视频）、和 `record_live` 一起用（录完在素材库里剪）。读完信息知道时长以后：开始超过时长就失败（不下），结束超过时长当成下到最后；
  这样一来从 0 开始的就是整个视频，去掉时间段、按整个下载（`drop_section`：任务和请求上的 `section` 清掉、`fmt` 里的「只下 …」去掉、记一句为什么。留着 `{start: 0}` 的话存进 queue.json，下次打开过不了核对）。
  恢复队列时时间段过不了核对的，去掉时间段再加，不丢任务。yt-dlp 选到的是单张图片时提醒一句、整个下。
- **网页（yt-dlp）**：加 `--download-sections *83-296`，精确剪切再加 `--force-keyframes-at-cuts`。yt-dlp 截片段只能交给 ffmpeg 下，所以不交给 aria2c。文件名 `%(title).150B 1.23-4.56.%(ext)s`
  （时间写法和素材库剪辑的片段一样，`ffmpeg::trim_label`；没写结束时用读到的时长）。
- **直链、M3U8**：没法只下一段，整个下完再用 `ffmpeg::trim`（素材库剪辑的同一个函数）截出这一段，删掉整个文件，进度在「处理」那一步。
  读不出时长、其实是图片、截失败（编码截不了、文件有点坏、磁盘满）时整个保存并说明（`drop_section`，不标片段），不把下好的整个文件删掉；Captae 正在退出时照旧算没下完。
- **下完以后**：4.5 的「比网页说的短很多就是试看片段」不核对只下一段的任务。素材库标题后面加上时间段；`assets.clip = 1`（老的素材库打开时补列），按链接查「下载过没有」（`find_by_url`）时跳过，
  和直播录像一样（插件按钮、发给 AI 找现成素材都不把一段当成整个视频）；从它转换、剪辑出来的跟着标。手机端导入（`captae-mobile` 的 `ImportInfo`）带 `clip` 和 `parent_id`（1.0 第 4 阶段加的，默认是整条、没有上一级）：手机上按剪辑方案导出的片段照样标。
- **界面**：任务的 `fmt` 后面写「只下 1:23–4:56」（下载列表、详情、插件面板都直接显示 `fmt`），任务上另有 `section` 字段。测试：`model::section_tests`、`ytdlp::tests::args_section`、`agent::tests::section_args`、
  `library::tests::clips_are_not_downloaded`、端到端 `tests/e2e.rs` 的 `section_download`（网页、直链、M3U8、AI 工具、开始超过时长各一次）。

### 4.10 图集：小红书图文、抖音图集（`engine/gallery.rs`、`sites/xiaohongshu.rs`、`sites/douyin/convert.rs` 的 `to_gallery`、`live_photo.rs`，2026-11-30，参考 sdown）

粘小红书图文笔记、抖音图集的链接也能下（原来报「这是图片帖，用插件下」）。桌面端、命令行、AI 助手、服务器都一样（1.0 起：抖音不靠桌面端也能读，见 4.8；小红书只看有没有登录状态）。
- **读取**（站点解析的登记表里、yt-dlp 之前，4.0）：结果是 `Probed::Gallery`（标题、作者、帖子地址、网站、来源头、每张的原图 / 备用地址 / 实况视频）。
  - 小红书：短链先跟一次；带这个网站的登录状态请求笔记网页，读 `window.__INITIAL_STATE__`（JS 字面量，字符串外的 `undefined` 换成 null，`new Set([…])`、`new Map([…])` 换成括号里的内容），`note.noteDetailMap[笔记编号].note`。
    `type` 是 `video` 的交回 yt-dlp；图文的每张从显示地址换成原图 `sns-img-qc.xhscdn.com/<fileId>`（和插件 `sites/xhs.js` 同一条规则），备用一个同尺寸的 JPEG（`?imageView2/2/format/jpg/q/95`，原图是 HEIC 时用它）；
    实况（`livePhoto`）的视频取 `stream.h264[0].masterUrl`。**要登录**：2026-11-30 实测不登录时网页跳到 404（「当前笔记暂时无法浏览」，error_code 300031）或登录页。
    所以没有 Captae 里的小红书登录状态（没登录，或者设置成从浏览器读，jar 里没有）时不读，交回 yt-dlp：视频笔记它不登录也能下，图文它报「图片帖」，小红书的模块再翻成「要登录」（`Site::retell`）。
    落到登录页报「要登录」；落到 404 / 300031 报「笔记暂时看不了：可能删了，或者链接不完整」（带着登录状态也会这样）。大陆以外 xiaohongshu.com 会跳到 rednote.com，
    reqwest 换域名跳转时去掉了 Cookie，用 rednote.com 的登录状态再请求一次落到的地址（落到登录页时取 redirectPath）。只认 noteId 对得上的那条笔记；地址只要 http(s)。
    带着登录状态的请求被挡在验证页、登录页时还不知道是图文还是视频，先让 yt-dlp 不带登录状态再读一次（`signed_out`，issue #32：登录过期以后，
    本来不登录也能下的视频笔记一直报「要验证」），读到就用它的；读不到（图文它报「图片帖」）还是报「要验证」「要登录」。
    网页里有 `__INITIAL_STATE__`、Captae 却读不懂时（网站改了写法）也这样再读一次，读不到报「暂时读不了这个网站（可能是网站改版了）」，不报「要验证」：
    issue #11 就是网页里多了一处 `new Set([])`，整份读不出来，图文一直误报「要验证」。
    只用到普通的请求和登录状态，不用网页环境：1.0 去掉了原来「只在桌面端读」的那一句，命令行和服务器上有小红书的登录状态就能读
    （那里怎么登录是网页版的事）。手机端不读（`Site::ready` 按 Runner 判断；手机上下好的图集现在只会把第一张存进相册，先不做）。
    测试开关 `CAPTAE_TEST_XHS_ORIGIN=http://127.0.0.1:端口` 把笔记网页改到本机的测试服务上读（只认 127.0.0.1）。
  - 抖音：`/note/<id>`、`share/note/`、`share/slides/` 和跳到它们的短链，取详情的办法和视频一样（4.8，在网页里读时打开的也是 `/video/<id>`）；`images` 不空就是图集，每张在 `url_list` 里挑 JPEG 那一档（`download_url_list` 带水印不要），
    实况的视频在 `images[i].video.play_addr`。
- **下载**（`queue.rs` 的 `run_gallery`）：存进「图片 › Captae › 帖子标题」，`01.jpg`、`02.png`……（扩展名按文件头认，服务器常给 octet-stream；超过 99 张时三位数）。
  一次 3 张，每张试 3 次（原图不行试备用地址；原图是 HEIC 时先用 JPEG 备用，备用怎么都下不了就留着 HEIC）；先写 `.part` 再改名；按文件头认不出的（CDN 给了 200 的错误页）算没下成，
  实况视频要是 MP4 / MOV（有 ftyp）；一个文件最大 200MB。已经有的按编号认（01 和 001 是同一张）。任务的 `gallery {n, done, live, failed}` 给界面：下载中写「第 4/9 张 · 已下载 7.4 MB」（速度按平均算），
  详情的步骤是「读取帖子 → 下载原图 → 放进素材库」；完成写「9 张，其中 1 张实况」。有没下成的任务照样算完成，写「2 张没下成 · 重试这 2 张」：重试重新读一次帖子（图的地址可能过期了），
  下好的按文件名认、不再下，接着放进上次的文件夹（失败的图集重试也重新读帖子）。一张都没下成才算失败。取消、移除没完成的图集：删掉这次下的、还没进素材库的文件，文件夹空了也删。
  AI 助手拿到的结果带 `gallery {images, downloaded, live_photos, failed, asset_ids}`；预设里下载之后的步骤对图集不做（记一句）。
  已知的、没管的：重试时按第几张对文件，帖子在两次之间改过（删了、换了顺序）时会对错；两个同名帖子几乎同时开始下，可能进同一个文件夹（`unique_path` 是开始时才查）。
- **入库**：每张一条（标题「帖子标题 · 3/9」，来源、网页、作者都是这条帖子；网站名存原文「小红书」「抖音」，显示时翻译），实况的视频是那张图的子素材，标题再加「· 实况」（按当时的语言，2026-11-30 Devin 在 Windows 上实测时两条同名不好认；素材库照常平铺、详情写「原素材」）。每张按「新下载的自动放进分类」走一遍（帖子里的图一般十几张以内）。
- **实况照片**（`live_photo.rs`）：JPEG 的 EXIF 里加 Apple MakerNote 17 号（MediaGroupUUID），视频原样换成 MOV、`moov` 里接一个 QuickTime 的 `meta`（`com.apple.quicktime.content.identifier`），写同一个编号。
  两个都先写 `.part` 再改名：先换 JPEG，最后放 MOV（MOV 在就算配好了，重试时按它认）。这个 `meta` 不能是 FullBox（ffmpeg `-movflags use_metadata_tags` 写的是 `udta` 里的 FullBox，AVFoundation 读不到，实测）；MOV 不加 faststart、moov 在最后，往后面接不挪 mdat。
  图不是 JPEG（PNG、WebP）时不配对，视频照原样存成 `.mp4`。做法参考 chengyi-card-layout 的 live-photo-engine.js（MIT），代码照格式自己写。
  核对：`work/sdown-ideas/test/b7/livecheck.swift` 用系统的 PHLivePhoto 从两个文件拼实况照片（不读写「照片」图库），ImageIO、AVFoundation 读出的编号一样，拼得出来。没有 still-image-time 轨道，封面就是这张 JPEG。
- **没做的**：计划里的「在抖音验证窗口里过了验证时，把网页那次请求到的详情留 10 分钟、接着下不用再开看不见的网页」没做：要往验证窗口里注入接回复的脚本，
  而这个脚本交出回复时会让页面跳走，打断正在做的验证。验证过以后看不见的网页和验证窗口用同一份存储，重新读一般一次就过。
- 实测（隐藏的测试版，`test/b7_real.py`，本机假的小红书笔记）：认成图集、2 张 + 1 张实况、1 张没下成、文件名、素材库一张一条和子素材、系统认实况、「重试这 1 张」只下缺的，都过。
  真的小红书（要登录）另外实测。真的抖音图集 2026-12-03 实测过两条（6 张、5 张，没有实况）：桌面端的隐藏网页、命令行的 deno 签名都读到，命令行下到的都是 JPEG；实况图的视频还没碰到真的样本。

### 4.11 微信视频号的分享链接（`sites/channels.rs`、`isaac64.rs`、`queue.rs` 的 `run_channels`，2026-11-30，参考 sdown）

用户 11-30 定的：视频号要加，配一个醒目的提醒。只认分享链接 `weixin.qq.com/sph/<编号>`；`channels.weixin.qq.com` 的网页版地址拿不到视频，报「只认分享出来的链接」。
- **借元宝解析**：`login.rs` 的 SITES 加了腾讯元宝（`yuanbao.tencent.com`，登录状态是 `hy_token`，设置里默认列出来、那一行写「元宝账号有被封的先例」）；`login::site_of` 把视频号分享链接对到元宝，
  所以任务带的是元宝的登录状态，失败那一行的「登录」按钮打开元宝。
  1. `POST yuanbao.tencent.com/api/weixin/get_parse_result`，`{"type":"video_channel_url","url":<分享链接>,"scene":1}`，带 Cookie：回 `data.playable_url`，里面有 token、eid。
  2. `POST channels.weixin.qq.com/finder-preview/api/feed/get_feed_info`（不用登录），`{"baseReq":{"generalToken":token},"exportId":eid}`。回复有两种样子，`channels::parse_feed` 都认：
     - 2026-12-02 和维护者用真元宝实测到的：`data.feedInfo` 里直接给 `h264VideoInfo.videoUrl`、`h265VideoInfo.videoUrl`（带好 token、`X-snsvideoflag`），作者在 `data.authorInfo.nickname`，
       没有 `decodeKey`，文件开头就是 `ftyp`（没加密）。取 H.264 那个（剪辑软件、老电脑都能放），没有就退到 `videoUrl`、再退到 H.265。两条真链接（5 分钟横屏 720p、15 秒竖屏）都下完、完整解码过。
       回复原文存在维护者本机 `work/channels/probe/real-1202/`。
     - 原来照 sdown、ltaoo 写的：`data.object.objectDesc.media[0]` 里是 `url` + `urlToken`、`decodeKey`、各档 `spec`。按 `levelOrder` 选最高一档（正数越小越高；标称码率不可靠），地址后加 `X-snsvideoflag=<fileFormat>`。
       真元宝实测时没碰到这种，留着（接口哪天换回来照样能下）。
  只发登录状态和普通的请求头，不冒充别人的设备标识（ltaoo 写死了一串，不抄）。`login::plan` 对分享链接只用 Captae 里登录的元宝（插件带来的是 qq.com 的 cookie，没用）。
  同一时间只解析一条（前面有一条在解析时写「前面还有一条视频号在解析」），两次之间至少隔 20 秒（写「等 N 秒」）。两个请求各 20 秒超时，读回复也算在里面。
  - 回来的样子对不上：报「元宝的解析方式变了，暂时下不了」（不归成「未知」）；`code` 不是 0 且带了原因：照说「元宝说：…」。
  - 元宝那一步 HTTP 401/403、回复里说没登录：报「要先在 Captae 里登录腾讯元宝」（失败的 `site` 存原文「腾讯元宝」，界面翻译）；两步的 429 算请求太频繁（按网站要求放慢自动重试），5xx 算网络问题。
  - `mediaType`（两种样子各在 `feedInfo`、`objectDesc` 里）：4 是视频；2（图文）、9（直播）说清楚下不了；视频本身看不了（「此内容暂时无法播放」）照原话说。
  - 视频地址只认 https、`qq.com` 下的（测试开关打开时除外）。标题取说明的第一个非空行。
- **下载、解密**：视频地址是直链（aria2，没有就 Rust 自己下）；有 `decodeKey` 时下完用 ISAAC64 解开开头 128KB（新的样子没有，只核对开头是 `ftyp`，任务记录里也不写「下完解开」）（`isaac64.rs`：种子 decodeKey 放在 randrsl[0]，从 randrsl[255] 往前取，每个数按大端拆成 8 个字节异或）。
  先在内存里解，开头是 `ftyp` 才写回、落盘（`sync_all`）；不是就删掉、报「解开以后不是视频，可能是加密的做法变了」；开头已经是 `ftyp` 的（上次解过）不再解。
  ISAAC64 自己写的，和 res-downloader（Apache-2.0）的 decrypt.js 在三个种子下生成的 131072 字节对过（测试里存了开头 64 字节、结尾 32 字节和整段的 SHA-256）。
  保存位置和普通视频一样；只要声音、只下一段、改格式、预设里下载之后的步骤都不做（照原样存 MP4，任务里说一句）。
- **地址会过期、接着下**：视频地址带的 token 会过期。存的解析结果（info_json）只用半小时，过了重新解析；CDN 回 400/401/403/404 时报「视频号的视频地址过期了，点「重试」会重新解析」（算网络问题），
  并把存的结果标成旧的。手动「重试」也清掉 meta 重新解析。重新解析出的和上次是同一个文件（`channels::same_file`：同一个地址、`encfilekey`、`X-snsvideoflag`，token 不算）就用同一个文件名、
  认 `.aria2` 标记接着下；不是就删掉上次下的、换新名字。已经下完（没有 `.aria2` 了）只是没来得及解开、入库的不再下。失败时（已删除、要登录这类）下到一半的文件和标记一起删。
- **第一次之前的说明**（下载页 `cp-chask` 弹窗）：三条：会用你的腾讯元宝账号（有被封的先例，建议用不常用的号）、画质是预览档不是原画（常见 720p）、只下你有权保存的视频（视频是加密的，在本机解开；微信改了做法时可能突然下不了）。
  点「我知道了，继续」记进设置 `channelsAck`，以后不再问；一次粘了几条、里面有视频号的也先弹。后端 `Core::add` 也查：没看过说明时插件、AI 助手、命令行交来的视频号链接报「先在 Captae 的下载页里粘一次视频号链接，看完说明」，不悄悄去解析。
  手机端（`apps/ios`、`apps/android`）这一轮没做说明弹窗：手机上粘视频号链接也走 `Core::add`，没看过说明时报的就是上面那句，指回桌面端。
- 测试开关 `CAPTAE_TEST_CHANNELS_ORIGIN=http://127.0.0.1:端口`：两个接口改到本机（解析成地址再查，只认 `http://127.0.0.1:端口`），只发假的 `hy_token=test`（不把真的登录状态发到本机）、不等 20 秒。
  实测（`test/b9_real.py`）：本机假的两个接口 + 用 res-downloader 的参考实现加密的测试视频：输入框的说法、说明弹窗、记住、选档、下完解开和原片逐字节一样、进素材库、设置那一行、没看说明时控制接口报错，都过。
  真的元宝（维护者登录的小号，2026-12-02）：只带 Cookie 和普通请求头就够；第一次实测时回复是上面的新样子，原来的代码报「元宝的解析方式变了」，改了以后两条都下完。登录过期怎么回还没碰到。

### 4.12 订阅（`subs.rs`、桌面端 `subs_cmds.rs`、`pages/Subscriptions.tsx`，2026-11-30，参考 sdown）

用户 11-30 定的：订阅做成侧栏新的一页（素材库下面）。能订阅的是 YouTube、哔哩哔哩的频道和播放列表、播客的 RSS（`subs::list_kind`：channel / playlist / podcast；一条帖子里几个视频的是 post，订阅不了）。
- **存哪**：素材库同一个 SQLite 里的两张表（`library.rs` 的 SCHEMA）：`subs`（链接、列表的键、标题、种类、只提醒还是自动下载、自动下载的格式、上次查的时间、连着失败几次和原因）、
  `sub_items`（里面出过的条目，`UNIQUE(sub_id, item_key)`）。两张表的编号都是 AUTOINCREMENT，删了的不复用：下载任务里存着条目编号（见下），复用了会回写到别的条目上。
- **条目的键**（`entry_key`）：播客用 RSS 里那一集的 guid（yt-dlp 塞在地址后面的 `#__youtubedl_smuggle=` 里），enclosure 地址换托管、换统计前缀时会整批变；
  有自己编号的（YouTube 视频编号、B 站 BV 号）用编号，yt-dlp 升级改了链接写法也不变；编号是 Captae 按排第几补上的（等于序号）会随出新的错位，用链接。
- **列表的键**（`list_key`）：网站 + yt-dlp 给的列表编号，`youtube.com/@X`、`@X/videos`、`/channel/UC…` 是同一个频道，认成同一个订阅；同一个链接、同一个键再订阅（含两次同时提交）报「已经订阅过了」。
  认识的网站上的一条帖子（一个视频、一条推文）订阅不了；认不出的网站多半是播客的 RSS，读了再说。格式只认界面上那 9 种。
- **读列表**：用现成的 `ytdlp::probe_url`（`--flat-playlist`），只认 `Probed::List`；和下载页粘链接一样带登录状态（`Core::auth_for_url`），B 站空间不带容易被风控，私密的播放列表也要。
  播客的 RSS 也交给 yt-dlp 的通用提取器，不另加 XML 依赖。`--flat-playlist` 不给发布时间，条目的时间是 Captae 第一次看到它的时间。
  存的标题去掉「{channel} · 频道里最新的视频」这个后缀（按当时的语言）。
- **新和旧**：订阅时已经有的都记成 `old`（看过了，不列出来），以后查到的才是 `new`（`INSERT OR IGNORE`，同时查也不重复）。
  状态：new、queued（加进下载了）、done（下完了，记着素材编号）、failed（没下成，能「重试」）、skipped（不要了）、old。订阅页新的全列，处理过的列最近 400 条。
- **什么时候查**：Captae 开着时每 6 小时查一次到期的（核心库的 `ops::background`，1.0 之前在桌面端的 `subs_cmds::schedule`：启动 60 秒后第一次看，之后每 10 分钟看一次哪些到期了，几个之间隔 3 秒）；关着时不查，打开后补查。
  一次只查一个订阅（正在查的跳过）；连着失败 3 次标「查不了」并写原因（退出 Captae 时被结束的不算）。「现在查一遍」查全部，按钮转到查完，查完说一句（没有新的、几个没查成）。
- **加进下载、回写**：`Core::add` 时下载请求带着条目编号（`AddRequest.sub_item`，跟着任务存进 queue.json）——任务编号每次打开 Captae 都从 1 重排，不能按任务编号认。
  先把条目从 new / failed 改成 queued、改到了才加任务（双击只加一个）；任务结束按条目编号回写 done（有一个下完就算，选条目拆出几个任务时也一样）/ failed（只从 queued 改），改了就发 `subs` 事件让开着的页面刷新。
  没下完就被取消、删掉（又没有别的任务在下它）：改回 new，能再下。条目上记的任务编号只给「查看」用：新任务加进来时更新，打开 Captae 时对一遍账（`subs::reconcile`，队列恢复以后）——
  队列里没有它的任务了的 queued 改回 new，任务编号换成这次的、没有的清掉。
- **自动下载**：查到新的直接加进下载（来源记 `subs`，用这个订阅选的格式，和自己粘链接一样排队）。一次查出超过 10 个新的不自动下载，只记成新的，提示条说「一次太多，没有自动下载，去「订阅」里挑着下」
  （网站改了条目链接的写法、播客换了托管时可能整批算成新的）。只提醒的：在订阅页「新的」里点「下载」才加；「不要了」从「新的」里拿掉，能「改回新的」。
  自动下载时 RSS 的作者能让 Captae 去请求 RSS 里写的任意 http(s) 地址（包括局域网），和普通播客客户端一样，算设计取舍。
- **告诉用户**：查到新的发 `Event::Subs { fresh, news }`：侧栏「订阅」旁边写还没处理的数目，每个有新的订阅弹一条「{title}有{n}个新视频」。
- **从下载页订阅**：粘了频道、播放列表、播客链接停在选条目时（`Job.listKind`，重开 Captae 恢复出来的也带着），选条目那里有「订阅这个频道 / 播放列表 / 播客」，点了用默认设置（只提醒）订上，按钮换成「订阅了」。
- 从外面打开订阅页（`--page subs`、插件和控制接口的 `page: "subs"`）也认。

**直播间（`live.rs`、`sites/douyin/live.rs`、`sites/bilibili.rs`，2026-12-30，群里要的）**：直播间是订阅的一种（`kind = live`），表、订阅页、任务回写都共用，查法和什么时候录另走一套。
- **哪些链接**：`live.douyin.com/<数字>`、`live.bilibili.com/<数字>`（短号换成长号，两种写法认成同一个）。抖音的分享短链和个人主页，主播正在播时能换出房间号，没在播时换不出，照实说要填直播间链接。
- **怎么查有没有开播**：抖音 `live.douyin.com/webcast/room/web/enter/`，要一个访客 `ttwid`（HEAD 一次首页拿到，进程里留着；不认了接口回 200 空内容，重新要），不要签名；B 站 `room/v1/Room/get_info`，2 是轮播投稿视频，不算开播。都不用登录。
- **多久查一次**：每个一分钟（`EVERY_MS`），连着没查成的翻倍，最长半小时（正在播的最长两分钟，断网停了的网好了就接着录）。不算进 `subs::next_due`：按量计费的平台睡着时不为它叫醒（一分钟一次就一直计费）。
- **一场一条**：条目的键是 `live:<这一场>`（抖音 `id_str`、B 站开播时间），同一场断了再录的是 `…#2`、`…#3`。订阅上的 `live_now` 是正在播的那一场。开播在「只提醒」「自动录」下都弹一条「{title}开播了」（`News.live`）。
- **自动录**：加一个 `record_live` 的任务并标成马上开始，不占「同时下几个」的名额。任务结束而这一场还在播就接着录下一段；一段不到一分钟、或者没录成的，隔 2、4、8 分钟再试，最长 10 分钟，失败的任务只留最新一个。
  人点了「停止并保存」（`Rec.by_user`）、取消了的，这一场不再录，订阅页有「接着录」。用户自己在下载页录着同一个直播间时不另开一个。「只提醒」的点了「从现在开始录」以后，断了也接着录。
- **下播**：连着两次查到没在播才算（主播断线重连会闪一下）；还在录的停下来保存，没录的那条改成 over。直播流两分钟没有新内容也停下来，接着录下一段（每 15 秒看一次，不管直播间查不查得成：断网时两样一起坏）。换了一场时等上一段存完再录（两个任务的中间目录按链接算，是同一个）。
- **抖音直播怎么录**：yt-dlp 2026.12.12 没有抖音直播的提取器，所以 Captae 自己把各档换算成 yt-dlp 的格式表。先用 HLS（交给 ffmpeg，停得干净），没有的那档用 FLV；`quality` 用网站给的等级（原画和蓝光一样大）。B 站照旧是 yt-dlp 读，前后补上主播名字；未登录最高到「超清」（720p），登录了、直播间又有 4K 时能到 4K。
  yt-dlp 不给 B 站直播各档的分辨率，按档位的名字补上高度（`bilibili::name_heights`），不然选「1080p」「720p」对不上，总是录最高档。
  只要声音的，录 720p 起最小的那一档再抽（实测抖音各档的声音一样，约 145 kbps）。
- 粘没开播的直播间链接报 `live_upcoming`，按钮是「开播了自动录」，点了就订阅。
- 没做：Captae 不拦着电脑睡觉，睡着时看不到也录不了（界面上写着）；录多久不设上限，也不按大小分段。

### 4.13 去掉赞助片段（`sponsor.rs`，2026-12-30，微信群用户对照 Downbit 提的）

只做 YouTube：`Settings.skipSponsors`（默认关）、`sponsorKinds`（默认只有 `sponsor`），这一次要不要由 `AddRequest.skip_sponsors` 定（没写照设置）。入口：设置 › 下载（桌面端、网页版共用 `dialogs/SettingsSponsor.tsx`）、
下载页「+」菜单（认出 YouTube 链接才有）、AI 助手 `download` 的 `skip_sponsors`、命令行 `--skip-sponsors`；插件、订阅、手机交来的任务照设置。

- **标注**：SponsorBlock 的 `GET /api/skipSegments/<视频编号 SHA-256 的前 4 位>`，回来一批、在本机挑出要的那个。10 秒超时、失败再试一次，404 是没人标过。标的时候的时长和现在差得多的不要（照 yt-dlp 的规矩：
  差不到 1 秒，或者不到 5 秒而且不到片段长度的 5%），重叠和挨着的合并。地址可以用环境变量 `CAPTAE_SPONSORBLOCK_API` 换（自己的镜像、测试）。查不到、连不上都整个下载，任务记录里说明。
- **剪**：下完、转格式以前，用按剪辑方案导出的那一套（`edl_export`，无损、拼成一条）留下别的段，再改回原来的文件名。留下的每段只能从关键帧开始，所以赞助的结尾往前收到关键帧：可能剩几秒赞助，不会少正片；收完不到 1 秒的不剪。
  文件和网站说的时长差 3 秒以上时时间对不上，不剪。剪不了时整个保存并说明。剪的时候取消、退出，下好的文件由 `tasks::Partial` 删掉（那时还没记到任务上）。
- **为什么不用 yt-dlp 的 `--sponsorblock-remove`**：不加 `--force-keyframes-at-cuts`（要重新编码）时，它剪完实际从哪接上是不知道的，网站字幕没法跟着对。
- **剪了哪些**（`Cuts`：原来多长、留下哪几段、每段在成品里从哪开始、去掉哪几种）存在 `asset_cache` 的 `sponsor_cuts`。网站字幕（`subtitle::platform_for`、`from_url`、双语的第二条、发给 AI）都按它挪时间，去掉的那几句不要；
  语音识别是听剪完的文件，不用挪。转成别的格式、长度没变的跟着带上。「以前下过就直接用」（`same_download`）只认按同样几种剪过的，要完整的时候不拿剪过的交差。`find_by_url` 照样算下载过。
  每段的开始是导出时量的（`Exported.starts`）：照搬包剪出来的每段会多带几帧，只按标的时间累加的话，真视频剪 6 处、到结尾字幕早了 0.68 秒。
- **没做**：B 站。那边的同类数据服务 bsbsb.top 在 2026-12 停了。
- 任务上有 `sponsor: {n, secs}`，列表和详情写「去掉了 1:32 赞助」；4.5 核对时长时减掉它。测试：`sponsor::tests`、`queue::tests::skips_sponsors`（本机假服务 + 假 yt-dlp，看接缝两边的颜色和字幕时间）。

### 4.14 把标题、封面、章节写进文件（`tagging.rs`，2026-12-30）

下完以后把标题、作者、上传日期、封面、章节写进文件，拿到别的播放器、媒体库里也看得到。设置 `embedInfo`，默认开。
- 不用 yt-dlp 的 `--embed-metadata` / `--embed-thumbnail`：它封面写不进去时整个下载算失败，也管不到 M3U8 和视频号。Captae 用 ffmpeg 自己写一遍，画面和声音照搬（`-c copy`），
  先写到旁边的隐藏文件，ffprobe 核对编码、大小、时长都没变才换上去。**写不进去不算下载失败**，任务记录里说一句，原来的文件一个字节都不动。
- 哪些写：yt-dlp、M3U8、视频号下的 MP4、MOV、M4A、MKV、WebM、MP3、FLAC、WAV、Opus、Ogg。WebM、WAV、Opus 放不了封面，FLAC、WAV 放不了章节。
  直链（原文件，不动）、图片、图集、直接用了已有文件的不写；手机上没有 ffmpeg，不写；高级参数里自己写了 `--embed-*` 的听他的。
- 来源链接不写进去（里面可能带着账号的 token）。文件自己带着封面的（播客的 MP3）留着它的。封面太小的（B 站老视频给的是 1×1 的透明图）当没有。
- 章节来自 yt-dlp 的 `chapters`，最多 500 章，只有一章的不写；只下一段、去掉了赞助片段时时间跟着挪（`tagging::chapters_in`、`chapters_cut`）。
- MP4 加 `-strict unofficial`：不加的话杜比视界、全景视频的标记会丢。MP3 用 ID3v2.3：Windows 的资源管理器只认这个。
- **带封面的文件，剪辑、拼接那几处要当心**：封面在 ffmpeg 里也是一路 video。`-map 0`、`-map 0:v` 会把它变成一路普通的画面（拼接、MKV 嵌字幕轨，改成只要 `0:v:0`）；
  只有声音的 M4A 剪一段时照搬封面，ffmpeg 6.1 会报错然后卡住不退（剪的时候加 `-vn`，封面不带过去）；转成视频格式也一样。以后新写 ffmpeg 命令时，画面用 `0:v:0` 或 `0:V`。
  测试：`tagging.rs` 的 `tagged_files_still_edit`。

## 5. 登录和人机验证

原则：用户自己登录、自己点验证，Captae 只是把登录状态交给 Captae Engine（yt-dlp 和各站点的解析）。不自动破解验证码，不绕过 DRM。登录状态有三个来源，按这个顺序用：

1. **浏览器插件带来的**：插件发下载、读取信息、发给 AI 时带上这个网站（标签页的主域名 + 媒体地址的主机名）的 cookies 和浏览器的 User-Agent。
   工具栏面板有「带上这个网站的登录状态」开关，按网站分别记，默认开。只给这一次用，不写进 `queue.json`、不进任务记录和错误原文、不给 AI 助手。
2. **Captae 里登录过的网站**：登录窗口里登录过 / 验证过的网站，读登录窗口自己的存储。
3. **读浏览器的登录状态**：设置里「也读取浏览器里的登录状态」，默认关（读 Chrome 会弹钥匙串授权，读 Safari 要「完全磁盘访问」）。用 yt-dlp `--cookies-from-browser`，
   只有 yt-dlp 会用（直链、M3U8 用不上）。可选 Chrome、Safari、Edge、Brave、Firefox、Vivaldi、Opera、Chromium；没有 Arc（yt-dlp 读不了 Arc 的 cookies）。

**YouTube 例外**（三个来源都一样）：第一次读取不带登录状态；报 `need_login` / `need_verify` 时，如果有可用的登录状态，当场带上再读一次（不用用户再点），这个任务之后的下载也带；
第一次用 YouTube 账号时提示一次（用账号大量下载，账号可能被 YouTube 限制）。

### 5.1 登录窗口（`apps/desktop/src-tauri/src/login.rs`）

- 任务报 `need_login` / `need_verify` 时任务行上有「登录 X」「在网页里确认」；设置里有「已登录的网站」（YouTube、哔哩哔哩、X、Instagram、抖音、TikTok 默认列出，可以登录、退出、清除，
  也能「登录其他网站」）；AI 助手页调用记录里要登录的失败也有「登录 X」。
- 单独的系统窗口（默认 1080×800，最小 560×520，系统标题栏「登录 YouTube」），同一时间只开一个，再要求登录别的网站时换内容。窗口里两块 webview：
  - `login-bar`：Captae 自己的界面（`index.html#/login-bar`，铺满窗口），上面一条工具条（锁 + 网站那块**当前的主机名** + 一句话 + 在浏览器里登录 + 取消 / 完成），下面一行说明。
    让用户看得到自己在哪个网站输密码；没加密的网页换成提醒色和「别在这里输密码」。状态由 Rust 用 `eval` 推过去，不需要事件权限。
  - `login-site`：网站自己的登录页，盖在中间。单独的数据存储（`data_store_identifier`，macOS 14 起生效，更低的系统用默认存储），Safari 的 User-Agent；
    只许跳 http / https，新窗口在同一个窗口里打开。
- **命令白名单（默认拒绝）**：所有 Tauri 命令外面包一层：主窗口全部能调；工具条只能调 `login_bar_state`、`login_done`、`login_cancel`、`login_browser`、`login_show_extension`、`js_log`；其余一律拒绝。
  网站那块的来源是远程网址，又没有任何 capability，Tauri 本身也会拒绝它调用命令（实测 `invoke('boot')` 被拒）。
- **拦截规则**：网站那块挂一条 WebKit 内容拦截规则（WKContentRuleList），`asset:`、`ipc:`、`tauri:`、`file:` 和 `asset.localhost` 一类地址一律不许加载（挂不上就不打开网站），
  网站不能用 `<img src="asset://…">` 试探本机文件在不在。网站那块先用一个不存在的地址 `https://captae-login.invalid/` 创建、马上再跳到登录页，asset 协议的跨域头永远对不上真实网站。
- **登录存储**：不用 Tauri 的 cookie 接口（它会去掉域名前面的点，删不掉 `.youtube.com`、也拿不到子域名的 cookie），桌面端用 objc2 直接读写 `WKWebsiteDataStore(forIdentifier:)`。
  测试版（设了 `CAPTAE_HOME`）的存储标识由数据目录算出来，碰不到正式版的登录状态。`<数据目录>/logins.json` 只记登录过哪些网站和时间，没有 cookie。
- **判断登录成功**：每秒读一次，这个网站的登录 cookie（YouTube `SAPISID`、B 站 `SESSDATA`、X `auth_token`、Instagram `sessionid`、抖音 / TikTok `sid_tt`……）出现或变了 → 记下、重试等着的任务、关窗。
  小红书的 `web_session` 访客也有（打开网页十几秒就发，值以 `030037` 开头），这样的不算登录（`login::is_guest`）；不排除的话窗口会自己关掉、显示成已登录。
  打开前就登录着的不自动关，等用户点「完成」；人机验证没有固定的 cookie，也等「完成」。「取消」、红色关闭按钮 = 关窗，任务留在失败。
- **关窗先卸掉网页**：macOS 上 wry 销毁 webview 时会多 retain 一次，WKWebView 永远不释放，网页在看不见的地方接着跑（抖音验证窗口关了视频还在出声）。
  所以关窗（完成、取消、红色按钮，红色按钮先 `prevent_close`）一律先藏起窗口、停掉页面里的声音和视频、两块 webview 跳到 `about:blank`，
  等网站那块报告空白页载入完（实测十几毫秒，最多等 2 秒）再销毁。跳空白页和销毁紧挨着发不行：空白页没来得及载入，旧网页照样在跑。退出 Captae 时直接销毁。
- **cookies 临时文件**：下载时把要用的 cookies 写成 Netscape 格式的临时文件（目录 700、文件建的时候就是 600），每个 yt-dlp / aria2 进程单独一份，进程结束就删；
  启动时删 10 分钟以前的残留。报错原文里的 cookie 值抹成 `***`。值里有制表符、换行的 cookie 跳过（yt-dlp 会把格式不对的整行打进报错）。
  登录窗口那条路给 yt-dlp 加 `--impersonate safari:macos`（这个 yt-dlp 支持时），插件那条路是 Chrome 一家的浏览器就只加 `--impersonate chrome:macos`、不另加 `--user-agent`（两个一起加 B 站会回空的格式列表）。
- Google 登录页在内嵌窗口里能打开、能输账号（用不存在的地址试过）；真账号在密码那一步会不会被拦，要等真人登录一次才知道。
- **通行密钥和存好的密码在窗口里用不了**（2026-11-29 查明）：macOS 只给拿到浏览器授权（`com.apple.developer.web-browser.public-key-credential`）的浏览器开放 WebAuthn，
  普通 App 里的 WKWebView 实测 `isUserVerifyingPlatformAuthenticatorAvailable()` 和条件式界面都是 false，`getClientCapabilities()` 却全说支持，网站据此先推通行密钥、然后失败；
  「密码」App / 钥匙串的自动填充是 Safari 自己的，不在 WebKit 公开接口里，点密码框什么都不弹，靠浏览器插件的密码管理器也进不来。所以改在浏览器里登录（下一条）。

### 5.2 在浏览器里登录

工具条上的「在浏览器里登录」（只在「登录」时有；「验证」没有：验证结果和 User-Agent、TLS 指纹绑在一起，浏览器里的拿回来用不了）：
在装了 Captae 插件的浏览器里登录，通行密钥、浏览器里存的密码都能用，插件把这个网站登录好的 cookies 交回 Captae。

1. 桌面端（`login.rs` 的 `login_browser`）生成一次性令牌，用最近连上来、报过会做这件事的插件所在的浏览器（插件 `hello` 带 `caps: ['login']`，宿主认出来的浏览器优先，
   见 `tasks.rs` 的 `ExtStatus::can_login`）打开插件的过渡页 `chrome-extension://<插件 ID>/popup/login.html#<令牌>`，怎么打开和「打开扩展程序页面」一样（`open_browser.rs`：
   macOS `open -a`，Windows、Linux 把地址交给浏览器程序；浏览器开着时转给开着的那个，实测两种都能打开插件自己的页面）。
   工具条换成「在 Chrome 里登录好会自动带回来」和「回到这里登录」（没有登录规则的网站：「登录好以后，回到这里点『完成』」）。
2. 过渡页（`apps/desktop/src/extension-popup/login/`，和工具栏面板同一套构建）拿令牌问插件后台 `login-begin` → 宿主 → 本机接口 `/v1/login/begin`，
   桌面端回要打开的登录页（和窗口里同一个）和要交哪些域名（这个网站的域名 + 退出时也清的，YouTube 连 google.com，`login::handoff_domains`）。
   插件后台记下「正在等登录」（`storage.session`，只有令牌和域名，30 分钟过期），过渡页跳到登录页。
3. 等待期间，登录页那个标签页（或者打开了这几个域名的标签页）换网址、载入完时，外加服务进程醒着时每 2 秒，插件读这几个域名的 cookies（带 `sameSite`），
   和上次交的不一样（只比指纹）就交给 Captae（`login-cookies` → `/v1/login/cookies`）。不监听 `cookies.onChanged`：它会让服务进程在用户浏览任何网站时都被叫醒。
   每个域名取两次：`getAll({domain})`（它和它的子域名的）加上 `getAll({url: "https://<域名>/"})`（会发给这个主机的，含上级域名的：`video.example.com` 的登录 cookie 常设在 `.example.com` 上），
   桌面端再按 `keep_related` 筛。上一轮迟到的 `LOGIN_GONE` 只停它自己那一轮（等回话时用户可能已经点了新的一次）。
4. 桌面端（`DesktopHandoff`）只认最新的令牌，只留这几个域名的、能写进存储的 cookie：
   - **有登录规则的网站**：浏览器这份里已经有登录 cookie 才动存储——先删掉存储里这个网站原来的（免得两个账号的 cookie 混在一起），再写进浏览器的，
     结束这一次（记下、重试等着的任务、关窗），把主窗口拿到前面，回插件 `done`。浏览器里还没登录时不动存储（不然会冲掉窗口里已有的登录）。浏览器里本来就登录着时，过渡页一报到就好了。
     写之前先把存储里原来的记下，写完回读一遍，`logged_in` 核对不过（某个系统的存储不收这些 cookie）就删掉写进去的、放回原来的，回 `done: false` 接着等，不说成登录好了。
   - **没有登录规则的网站**：看不出登没登录，最新一份先记在内存里，用户回来点「完成」时合并写进存储（不删原来的），写进去至少一个才记成「登录过」。
5. 令牌作废（这一次结束了、点了「回到这里登录」、换了网站、Captae 重新打开过）时插件收到 `LOGIN_GONE`，不再等；过渡页说「这次登录已经结束」。
   从没见过能用的插件、浏览器打不开、打开 10 秒插件还没来报到：工具条换成「浏览器里的 Captae 插件没有连上」，说明里的「浏览器插件」点了跳到主窗口的插件页。
   10 秒没报到时令牌留着（`Via.late`）：浏览器冷启动、恢复一堆标签页时可能要十几秒，晚到的报到照样接，工具条换回「等着」；浏览器打不开时令牌作废。
   Windows、Linux 打开浏览器时记的日志去掉 `#` 后面的令牌。
6. 写存储：macOS 用 `WKHTTPCookieStore.setCookie`（NSHTTPCookie，HttpOnly 用键名 `HttpOnly`、SameSite 照原样），Windows 用 WebView2 的 `AddOrUpdateCookie`，Linux 用 WebKitGTK 的 `add_cookie`。
   cookie 的值只在内存里经过（插件 → 宿主 → 桌面端 → 存储），不写日志、不进插件的存储。

已知：Captae 刚打开、插件还没来打招呼（每分钟一次）时，按钮会先说插件没连上；Google 在 Chrome 里给账号的会话 cookie 绑设备（DBSC）时，拿到 Captae 里可能用不久（和插件带登录状态下载是同一个风险）。
实测（2026-11-29，`work/login-browser/t_handoff.py`、`t_cmdline.py`）：开发版 + Chrome for Testing，插件没来打招呼、哔哩哔哩（没登录不动存储 → 种上 SESSDATA 写进存储并结束、本来就登录着马上好）、
本机测试网站（点「完成」写进存储）、令牌不对、回到这里登录、10 秒没报到、命令行和 `open -a` 交来的过渡页地址，日志里搜不到 cookie 的值。

### 5.3 导入 cookies.txt（GitHub issue #17，2026-12-17，`login.rs` 的 `login_import_cookies`、核心库 `login::plan_import`）

设置 ›「已登录的网站」里「导入 cookies.txt…」：选一个 Netscape 格式的 cookies.txt（浏览器扩展、yt-dlp、curl 导出的），写进登录窗口的存储，和在登录窗口里登录的一样用。
网页版早就能上传（17.3、`login_server.rs`），桌面端以前只有登录窗口、在浏览器里登录、读浏览器的登录状态三条路。

- 解析用网页版那一个（`login_server::parse_netscape`）：`#` 开头的是注释，`#HttpOnly_` 开头的是 HttpOnly 的 cookie，过期时间 0 是会话 cookie；
  格式不对时整份不收、说是第几行（不跳过坏行：两边认的文件一样，也不会悄悄只导进去一半）。文件最大 2 MB、最多 5000 个，去掉开头的 BOM（Windows 记事本存的）。
- **只收 Captae 认得的网站**（`login::SITES`，google.com 的跟着 YouTube），别的网站只在提示里说有几个没导入，过期的不要。
  理由：桌面端的存储就是登录窗口那个浏览器，下载也只按「登录过的网站」去读；浏览器导出的整份常有几百个网站（广告、统计、邮箱、网银），全写进去用不上，
  又把不相干的登录放进了 Captae，「已登录的网站」也会多出几百行。认得的网站有登录规则，导进来能照实记成「已登录」或「验证过」。别的网站照旧用「登录其他网站」。
  网页版是全收的：服务器的存储只给下载用，列表按交上来的网站列，两边的存储本来就不一样。
- 写法照「在浏览器里登录」（5.2）：这几个网站（连 `logout_also` 的域名）原来存着的先删掉，免得两个账号混在一起；一个都没写进去时放回原来的、报错。
  写完回读，按存储里实际有的算个数、看有没有登录 cookie，记进 `logins.json`（`How::Login` / `How::Verify`），再重试等着登录这些网站的下载（`login_waiting` → `login_retry`）。
  「退出」照旧是 `login_logout`，导入的和登录的一起清掉。
- cookie 的值只在内存里过一遍：日志里只有网站和个数，回给界面的只有网站、个数、状态。

## 6. 素材库、字幕、发给 AI

- 素材库表：`assets`（路径、标题、来源、时长、分辨率、封面、简介、文字稿、`live` 是不是录直播录的……）、`tags`、`assets_fts`（FTS5 trigram）、`agent_calls`（AI 助手调用记录）。同一个文件重复入库保留原来的 id。
- **文件权限**（2026-12，安全扫描 F8）：数据目录 0700；素材库（连同 `-wal`、`-shm`）、`settings.json`、密钥文件、`control.json` 一建出来就是 0600，旧版留下的打开时收回来（`config.rs`）。
  服务器模式下登录状态、AI 模型的密钥、代理密码都在素材库里。保存位置不动（用户自己的文件夹，别的程序要读）。Windows 上靠用户目录本来的权限。
  `kind` 除了 video / audio / image，还有插件存的网页 `page`（一个 .html）和复刻的整站 `site`（一个文件夹，`format` 存页数），查询时 `web` 表示这两种一起（见第 8 节「存网页」「复刻整站」）。
  后来加的列（目前只有 `live`）在 `Library::migrate` 里补：第一版建的素材库打开时补上，新列都带默认值，退回旧版时旧版照样能读写（它写明列名插入、按列名读）。
  界面里能转换、剪辑（胶片条和波形 + 两个把手）、拼接、换音轨、生成字幕、打标签、在访达中显示、移到废纸篓（提示条还在就能撤销）。
  多选以后也能一起移到废纸篓（GitHub issue #21，2026-12-17）：多选工具条上的按钮或 ⌘⌫（Windows、Linux 是 Delete），确认一次（写清几项、其中几项的文件已经不在了：打开确认框前按编号重读一遍，在 Captae 外面刚删掉的也算得对），
  一张提示条上的「撤销」把这一批都放回来。撤销靠的和单条一样是「晚一点再删」：提示条走了以后（6 秒到时间、或者被关掉；鼠标停在上面时 Sonner 不让它走，那就一直能撤销）桌面端一次调 `library_trash_many`（后台线程里一条条移，只发一个 library 事件，
  窗口在中途关了也照样做完，回移成的和没移成的各是哪几条）；网页版一条条调 `library_trash`，同时最多 4 条（每次请求都短，不怕被代理掐断）。没移成的放回网格，提示「有 N 项没移到废纸篓」和第一条的原因。
  真删的时刻跟着提示条走（`act.ts` 的 `deferUndoable`：`onAutoClose`、`onDismiss` 时做，撤销和真删只会有一个发生）。原来另有一个 6 秒的计时器，鼠标停在提示条上时过了 6 秒照样删，
  「撤销」还点得到、点了什么都不发生（2026-12-18 Devin macOS 实测多选；单条从 0.x 起就这样，演示构建里复现，`work/release-1.0/undo/undo_late.py`）。
  **批量选和清掉失效的**（2026-12-29，用户反馈：文件移走以后留下一堆缩略图，只能一个一个点）：多选工具条上有「全选」（⌘A 同一件事），选的是符合筛选条件的全部，没读到的几页也算（`data.ts` 的 `allMatching`）；
  按住鼠标拖能框选（`library/marquee.ts`）：没在多选时从空白处开始，多选着时从卡片上也能开始、框到的加进已选的，拖到上下边自己滚，按 Esc 这次不算；触屏上拖是滚动，不框选。
  筛选菜单有「只看文件不在了的」（`Query.missing`，在不在库里没有记，每次现查盘上，查的时候不占素材库的锁，一分钟内往后翻页用第一页查出来的那一份、不再看一遍盘；桌面端的 `library_query` 因此改成在后台线程上跑），详情里「文件已经不在了」下面也有入口；筛出来以后能一次全部移除。
  选中的全都是失效的时，工具条上的按钮变成「从素材库移除」，走 `library_remove_missing`：只去掉记录，去掉之前每条再看一眼，文件又回来了的（外置盘刚接上）留着，看不了在不在的（没有权限、网络盘报错）也留着。
  确认框和筛选后的说明都提醒外置硬盘、网络盘：盘没接上时上面的素材也算「不在了」。
- 字幕：先用 yt-dlp 取网站字幕（包括自动字幕，去掉 YouTube 自动字幕的重复行），没有再用 faster-whisper 本地识别。可以导出 SRT、VTT、TXT，可以烧录（附带的 ffmpeg 带 libass；有中日韩文字时用 `force_style` 指定系统自带的字体，见下），
  可以翻译（走设置里的「AI 模型」，见 6.1，没填就不提供）。DeepSeek、OpenAI、OpenRouter、Gemini 没填密钥也算没填好（`llm::missing_key`，界面 `lib/llm.ts` 的 `llmState`，两边一起改）。
  取原文、翻译都报进度；一整批一行译文都认不出来时再问一次，还不行就报错，不把原文当译文（2026-12-30，群里有人说翻译用不了）。
  取网站字幕时先读字幕列表，只下要的那一条（`subtitle::platform` → `fetch_one`，2026-11-28 改）：原来一次要 `zh.*,en.*,ja.*`，YouTube 会连机翻出来的几十种语言一起下，常被 429 拦。
  没指定语言时人工字幕、界面语言优先（`pick_track`；语言按 `subtitle::lang_base` 取，B 站的 AI 字幕代码是 `ai-zh`、`ai-en`，去掉 `ai-` 再取，算自动生成）；碰到 429 等 3 秒、8 秒各再试一次。实测 20 个有字幕的 YouTube 视频各下一条原始字幕，20 个都一次成功。
  本地识别的安装（`whisper_setup.rs`，2026-11-30 改）：找到的 Python 是链接、用它建环境失败时，换成它指向的真程序再建一次（uv 在 ~/.local/bin 放的 python3.12 是链接，用链接建的环境找不到标准库；不一律换真路径，Homebrew 的真路径在 Cellar/<版本号> 下，升级后就没了）。建好环境先查有没有 pip（Debian、Ubuntu 没装 python3-venv 时 `python3 -m venv` 有时照样建出没有 pip 的环境、退出码还是成功；有时退出码 1、目录留着，「请装 python3-venv」打在 stdout 上——建失败时删掉目录，stdout、stderr 一起看），
  没有就删掉环境、提示装 python3-venv；pip 装完先试 `import ctranslate2, onnxruntime, av, faster_whisper`，起不来不说「可以用了」。
  转文字时 stderr 一直读着（原来接了管道没人读，警告多了会把进程卡住），失败带最后一行原因或退出码（`whisper_failure`）。Windows 上缺微软 VC++ 运行库时 `import onnxruntime` 报 `DLL load failed`，ctranslate2 建模型时直接崩（access violation，什么都不打印），所以转文字失败时在 Windows 上再跑一次 `import_check`，认出来就给出装运行库的地址、说装好后重开 Captae（2026-11-30 Devin 的 Windows Server 2022 实测：装 vcredist140 后要重开 Captae 才好）。
  `captae_whisper.py` 的进度条类去掉 huggingface_hub 1.x 多传的 `name`（issue #3：macOS 15 的系统 Python 3.9 只装得上 1.8.0）。
  烧字幕的字体（`ffmpeg::cjk_font`，issue #5，2026-11-30）：不指定时 libass 用 Arial，中日韩的字靠系统找补字字体；macOS 上 CoreText 先给系统私有目录的
  `PingFangUI.ttc`，libass 打不开（`Error opening font`），有的电脑接着找得到下载好的苹方，有的找不到，字就成了方框。所以 SRT / VTT 里有韩文、假名、汉字时
  直接 `force_style='FontName=…'`：macOS 冬青黑体（Hiragino Sans GB，GB18030，繁体也有）/ Hiragino Sans / Apple SD Gothic Neo，Windows 微软雅黑 / Yu Gothic / Malgun Gothic，
  Linux Noto Sans CJK SC / JP / KR。ASS 有自己的样式，不动。
  选哪一种按数量（`cjk_lang`，0.5.0 发版前审查中-3 改的）：韩文比汉字和假名加起来还多才是韩文，假名至少有汉字的五分之一才是日文，其余都按中文；
  「・」「ー」和半角的「･」「ｰ」只算标点。原来出现一个假名或韩文字就整份换字体，中文译名里的「・」会让整份选到日文字体，日文、韩文字体缺简体字，方框又回来。
  Linux 上系统没装这种文字的字体时（`fc-list :lang=zh-cn|ja|ko` 查不到），指定字体也没用（fontconfig 退回 DejaVu，照样方框），先报「先装 fonts-noto-cjk」、不烧；fc-list 不在时不拦。
  **双语字幕**（`SubOpts.bilingual`，2026-11-30，参考 sdown；2026-12-17 用户要「把 YouTube 的双语字幕嵌进视频里面，用优雅一点的方法，像 Apple 那种」，加了译文从网站来、字幕轨和两种样子）：
  翻译打开时字幕面板多一行「字幕里写：只要译文 / 原文 + 译文」（记住上次选的，AI 助手的 subtitle 工具是 `bilingual`）。
  SRT / VTT 一句两行、译文在上（原文和译文一样的只写一行，这一句没有译文时只写原文），TXT 两行一组、组间空一行，文件名「视频.中文-en.srt」；逐句字幕表照旧原文、译文各存一份，文字稿只放译文。
  - **译文从哪来**（`SubOpts.translate_track`，面板上「译文从哪来」，只在网站字幕那一边）：`subtitle_tracks` 回 `second`（`second_options`，按界面语言挑、好的在前）：
    界面语言的人工字幕（简体中文界面先要 zh-Hans / zh-CN，繁体先要繁体，另一种也算）→ 网站自动生成的（B 站 AI 字幕）→ YouTube 自动翻译（`automatic_captions` 里不带 `-orig` 的，只在有 `-orig` 的 YouTube 写法时才算；
    和某条网站字幕同一个代码的不列，按代码下到的是人工字幕），最后是设置里的 AI 模型。字幕列表的缓存改名 `subtitle_tracks2`（多存一份 `autoTrans`）。
    下来的那条按时间对到原文上（`align_to`）：时间以原文为准，另一条每句按中点归到原文的某一句，不在任何一句里的归到 2 秒内最近的那句（更远的是片头的译者署名这类，不要），相邻重复的不接，中日韩相接不加空格。
    TED 的英文、中文人工字幕实测 315 句全对上（`align_real_tracks`、`bilingual_from_site_for_real`，两条都要给环境变量才跑）。
    下不成时（YouTube 自动翻译 2026-12-17 这台电脑上一连几次都回 429）：填了 AI 模型就换 AI 翻，任务说明写「网站上的译文没下成，改用 AI 模型翻译」；没填就报清楚、建议过几分钟再试或填 AI 模型。
  - **放进视频**（`task_subtitle` 的 `embed`：`track` / `burn` / `none`，老的调用只给 `burn` 照旧认；`style`：`plate` / `glow`）：面板上「把字幕放进视频」打开以后选「怎么放：字幕轨 / 烧进画面」（默认字幕轨），
    烧进画面时再选「样子：半透明底 / 柔光」，两样都记住上次选的。都是另存一份新视频、放进素材库挂在原素材下面（返回值字段名沿用 `burned` / `burnedId`，多一个 `embed`）。
    - 字幕轨（`embed_tracks`，不重新编码，几秒）：MP4 / M4V / MOV 放 mov_text，WebM 放 WebVTT，MKV 放 ASS（带选的样子，IINA、VLC、mpv 和 Captae 自己的播放器照样子显示），别的封装（FLV、TS……）出 MKV。
      双语放两条：「译文 + 原文」一条（默认打开，语言标译文的）和原文一条；单语一条。语言按 ISO 639-2 标（MP4 用 T 码 zho、deu，MKV 用 B 码 chi、ger），名字是这门语言自己的叫法（「中文 + English」）。
      每句合成一行（网站字幕一句里自带的换行去掉），折行交给播放器。只取原视频的画面和声音，原来的字幕轨不带。AVFoundation 读出来是 Chinese、English 两个字幕选项（苹果设备上按系统的字幕样式显示，默认不开，在字幕菜单里选）。
    - 烧进画面（`burn_result` → `styled_ass`，单语、双语都用；读不出画面大小时照旧用 SRT）：画布是视频画面的大小（按转正以后的宽高，`ffmpeg::display_size`），字号、边距、光晕按短边算
      （1080 的短边：双语主行 52、原文 37，单语 56；左右边距是宽的 8%，底边距短边的 7%）。主行（双语时是界面语言的译文）白、半粗；原文白色 85% 不透明、常规；两行之间垫一行很矮的空行。
      一句一条事件「主行\N{\rSub…}…原文」，两行总在一起（分成两条事件时 libass 按碰撞摆，长句折行以后上下会乱）；一句里自带的换行合成一行，让 libass 按宽度折。
      「半透明底」是 BorderStyle 4（libass 0.17 起：整条事件一块底；逐行的 BorderStyle 3 两行接缝处叠出一道深色），底是 45% 不透明的近黑、边上略虚，描边全透明（不然字上一圈黑边）；更老的 libass 不认 4，当成描边画，成了一圈半透明的粗暗边，照样看得清。
      「柔光」不要底板：半透明的暗描边再虚化成一圈柔光，加一点点阴影。字体按各自的文字选（同上，西文用 Helvetica / Arial / DejaVu Sans）；花括号、反斜杠换成全角的，不当成 ASS 命令（认字体时这三个不算中文）。
      样子的草图和真烧的对照在维护者本机 `work/issues-1217/subs-design/`、`yt-real/`。
  Linux 上没有中日韩字体时照样先报、不烧（ASS 也查文字）。
- **显卡编码**（`ffmpeg.rs` 的 `Job::run`、`video_encoder`，2026-11-30，参考 sdown）：重新编码成 H.264 的地方（素材库的转换格式、嵌字幕、精确剪、拼接、剪出这一句，
  还有下载完转成 MP4、只下一段的截取、预设里的转换）都写的 libx264，
  设置「下载」一组的「用显卡加速转换」开着（默认开，`hwEncode`）时 `Job::run` 换成显卡的编码器：macOS `h264_videotoolbox`，Windows 依次试 `h264_nvenc`、`h264_qsv`、`h264_amf`，
  Linux `h264_nvenc`、`h264_vaapi`（`/dev/dri/renderD128` 起找设备，滤镜后面接 `format=nv12,hwupload`；碰上 `-filter_complex` 的拼接不换）。
  第一次用时跑 `ffmpeg -encoders`，列出来的再试编 3 帧（编译时带了 nvenc 不等于有那块显卡，15 秒没好算不能用），结果按 ffmpeg 的路径记住；同时开了几个转换时只试一次。
  VideoToolbox 的 `-q:v` 只有 Apple 芯片支持（Intel Mac 报 qscale not available），Intel 版上试编码过不了，照用 libx264。
  画质按 libx264 的 crf 换算（crf 20 → VideoToolbox `-q:v 65`、nvenc `-cq 23`、qsv `-global_quality 23`、amf `-qp_i 21 -qp_p 23`、vaapi `-qp 23`）；另给了码率（剪辑的「码率」）时不加恒定画质。
  实测（20 秒 1080p 真实视频，Apple Silicon，SSIM 对原片）：libx264 crf 20 7.2MB / 0.994 / 2.7 秒；VideoToolbox q65 9.4MB / 0.987 / 1.1 秒，q70 12.9MB / 0.991，q75 15.9MB / 0.993
  （≈ libx264 crf 23 的画质、2.85 倍大）。VideoToolbox 同样大小时画质差一截，取 65：快一倍多、文件大三成、看不出差别。
  显卡编不了（驱动、分辨率超出上限、这块卡不认某个参数）时任务说明写「换成普通编码重来」（`tasks::note`：任务里的一个 task-local，深处的步骤不用一路传 Reporter；
  素材库的处理进度里跟在百分比后面），用原来的参数再跑一次，不报失败。不退回的：Captae 正在退出（ffmpeg 是被结束的，再起一个 libx264 会留在后台）、
  磁盘满、没有写入权限、找不到文件、源文件读不了（换编码器也一样）。连着失败 2 次（比如 4K 以上超出它的上限）这次打开 Captae 就不再用显卡。
  下载、预设这些不在素材库任务里的，换回普通编码只记日志。拼接时比对视频流的 encoder 标签：一段显卡编、一段 libx264 编的（剪出几句时有一句退回了）参数集不同，不直接接、重新编码。
  高级模式带了额外 ffmpeg 参数的不换。附带的 ffmpeg：macOS 的带 VideoToolbox；Windows、Linux 的 BtbN 版带不带 nvenc、qsv、amf、vaapi 等 Devin 的虚拟机上核对，不带的那个平台就一直用 libx264。
  三个平台实测（Devin，0.4.0 包里的 ffmpeg）：Windows 走 DirectWrite，不指定也会补字（中文补成微软正黑 UI），指定后直接用微软雅黑 / Yu Gothic / Malgun Gothic；
  Ubuntu 没装中日韩字体时不管指不指定都是方框（和 issue #5 一样），装了 fonts-noto-cjk 后不指定会把中文、韩文都补成日文字形，指定后各用各的。
  macOS 26.6（AssetsV2 里没有下载好的苹方）原样复现了 issue #5：不指定时中文全是方框（打开 PingFangUI.ttc 失败几千次、找不到别的补字字体），日文、韩文碰巧补到了ヒラギノ、Apple SD Gothic Neo；指定后三种都直接读 /System/Library/Fonts 里的字体，正常。
- 发给 AI：一个视频变成 AI 能直接读的材料——720p 下载（已经在素材库里就直接用）、取文字稿（网站字幕优先，其次本地识别）、挑关键画面（每秒 4 帧扫一遍全片，按时长平均分段，每段取变化最大的那次换镜头稳定后的画面、没有换镜头取中间，避开黑场闪白；默认按时长 6–12 张，AI 助手最多可要 20 张，见 `ffmpeg::keyframes`），
  写出 `context.md`、`frames/`、`transcript.srt`、`meta.json`，再把文字、HTML 和图片文件放进剪贴板。插件里的「发给 AI」带浏览器的登录状态（同一个开关），AI 助手调 `share_video` 不带。
  多视频的帖子：插件认出网页上是哪一个时带 `playlist_item`（`ShareOpts`，插件 → 宿主 → 本机接口一路带过来），只下、只发那一个（这时不按帖子地址找素材库里已有的，同一条帖子的几个视频记的是同一个地址）；
  没带第几个、读回来又是列表时（工具栏面板、右键菜单那两条路不比对），把停在「选条目」的下载任务取消、从列表里去掉，报「这条帖子里有 N 个视频，不知道要发给 AI 的是哪一个」（原来报「视频没有下载成功」，还留下一条任务）。

### 6.0 逐句字幕和搜台词（`library.rs` 的 cues、`subtitle.rs` 的 store_cues / cut_lines / backfill_cues，2026-11-30，参考 sdown）

- **表**：`cues(asset_id, lang, src, start_ms, end_ms, text)`，每条素材每种语言一份；`src` 是 platform 网站字幕 / whisper 本地识别 / translated 翻译出来的 / file 旁边已有的字幕文件。
  全文检索 `cues_fts` 是外部内容的 FTS5（trigram，文字只存一份，sdown 同一段字存了 4 份），插入、删除、更新三个触发器同步；删素材时外键连带删、触发器删索引。
  表和触发器写在 SCHEMA 里（`CREATE … IF NOT EXISTS`），旧库打开时就有；旧版 Captae 不认识这两张表也照样能读写（删素材时触发器照样跑）。
- **写入**：`subtitle::run`（素材库「生成字幕」：原文一份，翻译了的话译文另一份，语言是翻译的目标）、`from_url`（插件下的字幕，素材库里有这个视频时；同样原文、译文各一份）、`share.rs`（发给 AI 时取的文字稿）。
  `assets.transcript` 照旧写纯文字（素材库的全文检索、发给模型的分类材料用它）。写不进逐句字幕只记日志，不算失败。
- **旧素材回填**（`backfill_cues`）：桌面端启动 30 秒后（核心库的 `ops::background`，见第 16 节），有文字稿、还没有逐句的素材（最多 500 条），找旁边的「名.语言.srt / .vtt」读进来；不联网、不跑识别，试过的记 `asset_cache` 的 `cues_backfill`，下次不再找。
  中间那段要像语言代码（「名.1.5.en.srt」是别的视频的，不认）；重名时的第二份「名.en (2).srt」算 en，同一种语言只读一份。
- **搜索**（`search_cues` / `search_cues_in`）：3 个字以上全文检索（短语），不到 3 个字（中文两个字的词很常见）退回 LIKE（转义 `%` `_`）。
  网格那一路（`Library::query`，搜索结果里「标题和标签」那一组）不到 3 个字时原来只查标题、简介、标签、分类、封面描述，**1.0 起也查逐句字幕和文字稿**
  （3 个字以上的全文检索本来就含文字稿那一栏，两个字的词却搜不到字幕里说过它的素材）。最多看 5000 句，按素材分组、素材按入库时间倒序，每个素材前几句（按时间）、另报还有几句。
  同一条素材同一时刻原文和译文都搜到时只算一句（原文那句）。可以只搜某一类（素材库顶上的类型筛选是视频、音频时带上；图片、网页不搜）。
  已知：不到 3 个字的 LIKE 要扫整张表，几十万句的超大素材库里一次一两百毫秒（这期间素材库的锁被占着），一般的库感觉不到；真成问题时再改成只扫最近的一批。
  实测（2026-12-03，发布版，`library.rs` 的 `short_query_timing`）：100 条素材 3 万句，网格那一路 6.5 毫秒、搜台词那一路 2 毫秒；300 条素材 9 万句，18 毫秒、6 毫秒（很常见的词搜台词要 23 毫秒）。没有改成只扫最近的一批。
- **界面**（`pages/library/CueHits.tsx`）：素材库搜索框有字时，网格上面一块「字幕里说到「…」的 · N 句」，按素材分组（封面、标题、来源、最多 3 句），搜到的字加粗（不另上颜色）。
  点一句：选中这条素材，详情的播放器从那一秒开始播（`Detail.tsx` 的 `seek`：播放器还没挂上、没读到时长时先记着，`loadedmetadata` 再跳；用完清掉，换素材再换回来不会又自己播）。
  勾选框一直在（看得出能勾）；剪刀有鼠标时悬停才出现（触屏上一直在）。素材库变了（删了、剪出来、生成了字幕）再问一次；网格空、字幕里搜到了时不说「没有找到」。剪出这一句、勾几句「拼成一段」走 `task_cut_lines` → `cut_lines`：每句前后各多 1 秒，精确剪（句子只有几秒，按关键帧切会差好几秒）；
  几句先各剪进临时目录（`cut-lines-…`，在 `tasks.rs` 的 SCRATCH 里，任务被取消也删）、再按勾的先后拼成一条放在第一句的素材旁边（只支持视频）；进度画在第一句那条素材的卡片上，结果挂在它下面。
  命令要等剪完才回来：界面点了马上说「正在剪出这一句」，剪好了再说「剪好了 · 查看」。
- **AI 助手、命令行**：`search_cues`（q、per、limit）、`get_cues`（asset_id、lang；回 lang、langs、cues）；`captae cues search <词>`、`captae cues get <编号> [--lang 语言]`。

### 6.1 分类和「用 AI 整理」（`categorize.rs`、`llm.rs`，2026-11-28）

- 每条素材最多属于一个分类（像文件夹），另外可以有 AI 加的标签。分类表 `categories`（名字、一句话说明、排序、`by`：ai / user）；`assets` 加 `category_id`（空 = 未分类）、`category_by`（空 = 还没整理过 / ai / user），`tags` 加 `by`（user / ai）。
  都在 `Library::migrate` 里加，带默认值，旧版照样能读写。分类名和 AI 看封面写的一句描述（`asset_cache` 的 `ai_caption`）写进全文检索的标签那一栏，搜分类名、搜封面上的内容都找得到。
- 模型由用户自己填（BYOK）：设置里「AI 模型」一组（地址、模型名、密钥），和字幕翻译共用。只走 OpenAI 兼容的 `/chat/completions`（`llm.rs`）：DeepSeek、OpenAI、OpenRouter、Gemini 的兼容接口、本地 Ollama / LM Studio 都是这个格式，界面上给了这几家的预设。
  要 JSON 时带 `response_format`，服务回 400 就去掉它再问一次、从回复里找 JSON；思考档位 `reasoning_effort` 只发给 DeepSeek（别家收到不认识的参数会报 400）。「测试连接」再发一张 64×64 的红色小图问颜色，回的 `color` 是 red 才记 `llmVision = yes`（按词比：「看不到你 shared 的图」不算）。
  地址是不加密的 http、又不是这台电脑时，设置里那一栏提醒一句（局域网里的 Ollama 照样能用）。
- 密钥不进 `settings.json`：单独存在同一目录的 `secrets.json`（600），序列化设置时跳过它，界面只拿到 `llmKeyHint`（「…3f9a」），填新的时才往回发。旧版写在 `settings.json` 里的，打开时挪过去。
  地址换成另一家（协议、主机、端口有一样不同，比如从 DeepSeek 的预设换成 OpenAI 的）时原来的密钥清掉，不发给新的地址（`patch_settings`）。
- 第一次整理（素材库顶栏的星星按钮，或者顶上的提示）：先说清楚会把多少条的什么发给哪个地址、大约多少 token →
  标题和简介看不出内容的（简介不到 40 字，或者标题是「xxx / X」）先看封面各写一句描述（6 张一批，`detail: low`）→
  提分类（开低档思考，最多拿 400 条当样本；类数跟着素材数走，平均每类七八条，最多 8 类）→ 逐批归类（40 条一批，关思考，置信度低于 0.35 的留在未分类）。
  模型的类比要的多时只要前面的；归类的回复里没有 `items` 再问一次，还不对就算失败（不能当成「都没分成」，那样确认时会清掉原来的分类和标签），模型漏掉的条目不动。
  结果先放在内存里给用户看：能改名、并进别的类、不要某一类；点「用这套分类」才写进素材库，关掉弹窗就是不要。同样的请求问两次，分出来的类不一样（实验记在维护者本机 `work/library-categories/`），所以分类要用户确认后固定下来。
  确认时先查重名（两类改成同一个名字就报错，要合并用「并进别的类」），再在一个事务里写（`Library::write`）；出错全部退回、结果还留着，改好了再点一次，不用重新整理。
- 之后新下载的（`queue.rs` 入库以后调 `on_added`）在后台往已有的分类里放（设置里能关），转换、剪辑出来的跟着原素材，不问模型；一条一条来，不同时发一堆请求。
  没分成的（网络、额度）留着，桌面端下次启动 20 秒后再试一次（`sweep`，一次最多 200 条）。「给未分类的归类」也只往已有的分类里放。
- 用户亲手放的（详情里的「分类」、多选的「放进分类」、AI 助手的 `library_set_category`）记成 user：AI 不再动它，最近 12 条带进提示词当例子。
  重新整理时，用户建的分类、用户改过名的分类、放着用户素材的分类（按确认那一刻算，整理途中才放进去的也算）原样留着；新提的类和原来 AI 建的同名时接着用原来那个（编号不变）；
  原来 AI 建的、这次没留下的删掉，里面的素材重新放。
- AI 归类的结果和写入在同一个事务里核对（`Tx::file_ai`）：等回复的这段时间里用户亲手放过的、要放进的分类被删掉了的不写，留着下次再归。分类编号不重复用（`AUTOINCREMENT`），
  放进、并进不存在的分类报错，素材不会挂在一个哪里都看不到的分类上。
- 发给模型的只有标题、简介（前 400 字）、来源站点和页面、上传者、时长、用户加的标签、封面描述；看不出内容时附上封面（设置里能关，模型看不了图时不发）、
  有字幕的附上字幕开头 300 字（声音没有封面，靠它；整理前的说明里写着条数）。文件路径、cookie 不发。
- 提示词只用英文；分类名、说明、标签按当时的界面语言写，存下来就是用户数据，换语言以后不翻（和标签一样）。
- 真模型实测（DeepSeek `deepseek-flash`，维护者的 45 条素材的副本）：12 秒，输入约 1.6 万 token、输出约 2500，周末价约 0.004 美元，45 条都放进了 5 个分类。
  `crates/captae-core/tests/categorize_live.rs` 是手动运行的测试（默认跳过，会花模型服务的钱），用法写在文件开头。

### 6.2 简单剪辑：剪辑方案、按方案导出、时间轴的数据（`edl.rs`、`edl_export.rs`、`timeline.rs`、`ops/edit.rs`，1.0，2026-12-03）

交互参考了 LosslessCut（标很多段、无损时从关键帧开始）和 Descript（按句子删），没有用它们的代码。

**剪辑方案（EDL）**：一条素材「留下哪几段、按什么顺序」，不动原文件。桌面端、以后的网页版和 iPad 读写的是同一份：

```json
{"v": 1, "segments": [{"id": 1, "start": 38.0, "end": 68.4}], "cut": [52.0, 63.0], "pad": 0.3}
```

| 字段 | 意思 |
|---|---|
| `v` | 结构的版本号，现在是 1。加字段不动它（旧版会丢掉不认识的字段）；改了已有字段的意思才加一。读到比自己新的版本报错、不当成空的（不然一改就把它盖掉了） |
| `segments` | 留下的段，`[start, end)`，秒。**数组的先后就是导出的先后**；空的 = 还没标过，整条都在。`id` 只是界面上认它用的（选中、拖动），同一份里不重复。段可以重叠（想把一段放两遍是可以的） |
| `cut` | 按字幕删掉的那几句（记句子的开始秒）。只用来在逐句列表里划掉、可以恢复；**导出不看它，只看 `segments`** |
| `pad` | 按字幕剪时留下的句子前后各多留几秒，默认 0.3（界面上能选 不留 / 0.3 / 0.5 / 1），最多 2 |

- 存在素材库的 `edls(asset_id 主键, version, data, updated_at)`，`data` 是上面这段 JSON，素材删了跟着删（外键）。表写在 SCHEMA 里，旧库打开时就有，旧版 Captae 不认识它也照样读写素材库。
  和默认的一样（没有段、没删句子、留白 0.3）时不占一行。
- 写的时候校验（`Edl::checked`）：只有视频和声音能剪、要知道片长；每段起点小于终点（至少 0.01 秒）、在片长以内；最多 2000 段；编号不重复；`cut` 去重排好。
  终点比片长多出不到 1 秒的收回到片长（播放器读到的时长和素材库里 ffprobe 读的能差零点几秒，拖到头就是这种）。导出之前再校验一遍（文件后来换成短的了）。
- 命令：`edl_get`（没存过回默认的）、`edl_set`（回存下的那一份）。

**按字幕改方案**（`edl::cut_lines` / `keep_lines` / `restore_line`；界面是 `pages/library/player/edl.ts`，同一套规则）：

- 删一句：从留下的段里减去这一句自己的时间，句子之间的画面留着（电影里两句话中间常常是动作，不是空白）。还没标过段时从整条开始减。
- 留白：紧挨着的前一句、后一句要是还留着，给它们各留 `pad` 秒，这一句要减的范围相应缩一点（字幕的时间卡得紧，不留会吞字）。
  隔得比留白远的句子不受影响，所以留白只在句子挨着的地方起作用。
- 紧挨着的那一句已经删了：它要减的范围按现在的情况重算一遍再减（当初给这一句留的那一点不用留了）；两句中间隔着不到 0.5 秒的空也减掉（留着只是画面一闪）。
  这样一句一句删和一次删几句，结果一样。
- 减完剩下不到 0.2 秒的一小截不要（时间轴上拖出来的段最短也是 0.2 秒）。
- 只留几句：每句前后各多留 `pad` 秒，留白重叠的并成一段，其余的句子都记进 `cut`。恢复一句：把这一句自己的时间加回去，和挨着的段并起来；都恢复了、回到整条，算作没标过。
  整句都在片子结束以后的句子（只下了一段的片子配着整条视频的字幕）留不出东西：「只留几句」不把它算成一段，恢复它也不加回什么。
  照算的话是一个起点在终点后面的段，整个方案存不上（`Edl::checked`）。
- 改留白只管之后的操作，已经减过的不重算（方案里只记「留下哪几段」，不记减之前的样子）。
- 这套换算核心库和界面各有一份，用同一组例子核对：`crates/captae-core/src/edl_cases.json`（23 个），核心库是 `edl.rs` 的 `shared_cases`，界面是 `node --test apps/desktop/src/pages/library/player/edl.test.mjs`。改规则时两边一起改、例子一起改。
- 「连停顿一起删」（做口播、播客的人想要的）1.0 不做。

**导出**（`task_export_edl`，`edl_export::export`）：选项 `{lossless, join, only}`，默认无损、拼成一条。

| | 拼成一条 | 各自导出 |
|---|---|---|
| **无损** | 每段从起点前面最近的关键帧开始，`-c copy`；各段先剪进 `<数据目录>/work/edl-…/`，再用 concat 接起来 | 每段直接剪到原文件旁边 |
| **精确** | 每段从标的那一帧开始重新编码（`ffmpeg::trim` 精确的那一档，显卡加速和回退照旧，见上面「显卡编码」），再接起来 | 同上，一段一个文件 |

- 无损时起点先在这里换成关键帧的时间（`library_keyframes` 的那张表）再交给 ffmpeg，结果里的 `ranges` 写着每段实际的 [起, 止]。
  只有声音的文件没有这个区别，一律直接复制。只留一段、或者 `only` 指了一段（段列表里的「单独导出」）时就是原来的「剪辑」：调同一个 `ffmpeg::trim`，文件名也一样。
- **无损的起点怎么落到标的那个关键帧上**：直接复制画面时落在哪个关键帧是 ffmpeg 按 `-ss` 自己找的，各种封装找法不一样（ffmpeg 8.0.1 和随包的 9.0.2 量的，表在 `edl_export.rs` 的 `cut` 的注释里）。
  MP4 只要 `-ss` 不早于关键帧就对，所以 `ffmpeg::trim` 直接复制画面时把 `-ss` 往上取到毫秒（关键帧在 3.333333 秒、写成 3.333 就退到前一个，开头多出一整个关键帧间隔）；
  MKV、FLV、从 MKV 转封装来的 MOV 还要再往后挪 0.05–0.2 秒才落得上；TS 往后挪到 0.13 秒以上反而跳到后一个关键帧（开头少一截）。没有一个偏移哪里都对，
  所以每段剪完拿成品的时长和「从这个关键帧起该有多长」比：没对上就换一个偏移重剪（`TrimOpts::seek_ahead`：0、0.06、0.25 秒，同一个文件上一段对上的那个先试），
  都对不上时用不晚于标的起点、离它最近的那一次（宁可多带一点，不丢内容），`ranges` 里照实写从哪起的。关键帧间隔不到半秒的分不出来，当成对上（差的也不到半秒）。
  更老的 ffmpeg 不保证：4.4（Ubuntu 22.04 的 apt 版）上 MP4、MKV 照样落得上，TS 不行，它对 TS 的 `-ss`、`-to` 不扣文件开头那 1.4 秒，起止都不对，换偏移救不回来。
  随包的不是这个版本，用户在设置里指定了这么老的 ffmpeg 才碰得上；测试在 ffmpeg 8 以下只试 MP4、MKV（`ops/edit.rs` 的 `lossless_export_starts_on_the_marked_keyframe`）。
- 拼成一条的文件叫「原名 (剪辑).扩展名」（英文界面是 (cut)），放在原文件旁边。精确剪时有的段是显卡编的、有的退回了普通编码（参数集不一样）：交给 `ffmpeg::concat` 重新编码，
  拼完把名字换回「原名 (剪辑)」（`concat` 自己是按第一段的文件名起名的，看着像只有第一段）。
- 是一个能取消的后台任务（kind = `export`，进度挂在这条素材上）。任务状态多了 `step: [第几段, 共几段]`（`tasks::Reporter::step`），界面按这两个数写「正在导出第 2 段，共 5 段」，不从 `note` 里猜；进度按各段的长短分，拼接算最后一成。
- 取消、出错时这一次写的东西一个不留：正在写的那个文件是 `ffmpeg::Job::run` 里的 `tasks::Partial`；已经剪好的几段也各挂一个 `Partial`，全部做完才留下（各自导出到第 3 段时取消，前两段也删）；
  拼接用的中间文件夹是 `tasks::Scratch`（名字开头 `edl-`）。
- 结果放进素材库、挂在原素材下面，标 `clip`（不是整个视频，按链接查「下载过没有」时不算）。回 `{assetId, assetIds, path, paths, files, secs, ranges}`。
- **无损不是一帧不差**：照搬原来的包，每段结尾会多带两三帧（B 帧的解码顺序）、声音按帧的边界切，一段长出 0.1 秒左右；拼起来以后每个接缝有 0.1 秒左右的停顿。
  实测（Tears of Steel 720p，12 分 14 秒，关键帧 0.75 秒一个）：5 段无损拼成一条 0.4 秒做完，起点都在关键帧上；标的 109.3 秒，按关键帧算 111.78 秒，文件 112.30 秒（多出 0.53 秒，一段 0.1 秒）。
  按字幕删 3 句以后精确导出：应该 721.77 秒，文件 721.81 秒，14 秒做完（VideoToolbox）。要一帧不差用精确。
  试过另一种拼法（concat 直接按入点、出点读原文件，不出中间文件）：总时长更准，但接缝处时间戳不单调（ffmpeg 自己改写，声音包挤在一起、画面时间倒退），没有用。
- 右栏「处理 › 剪辑」的小面板（`task_trim`）、搜台词的「剪出这一句」「几句拼成一段」（`task_cut_lines`）没有动：它们和这里只留一段时调的是同一个 `ffmpeg::trim`；
  `cut_lines` 的句子可以来自不同的素材、每句前后固定多留 1 秒，和剪辑方案不是一回事，没有硬并成一套。

**时间轴的数据**（都按需生成，缓存在缩略图目录下，文件名带素材编号和文件的修改时间，文件换了缓存自然作废；30 天没动过的，每次打开 Captae 以后第一次用到时清一遍）：

| 命令 | 做法 | 缓存 |
|---|---|---|
| `library_keyframes {id, from?, to?}` → `{keys, total, from, to}` | `ffprobe -show_entries packet=pts_time,flags` 只读包头、不解码，减掉文件自己的起始时间。不带范围是整条的；超过 2 万个时只给前 2 万个，其余按范围要（两头各多带一个）。`keys.length < total` 就是只给了一截 | `keys/<素材>-<修改时间>.json`，另在内存里留最近一份 |
| `library_frames_at {id, from, to, n, lane?}` → n 个路径 | 按「相邻两张隔多少秒」分级：0.5、1、2、5、10、15、30、60、120、300、600、1800、3600 秒，取不超过「每张占多少秒」的最大一级。每一级的小图落在固定的格子上（第 k 张是 `(k + 0.5) × 间隔` 秒），左右挪、同一级里放大缩小都用得上取过的。10 秒以上的级直接拿关键帧（`-noaccurate_seek`），再细的要准确的那一帧。高 120。同时最多 4 个 ffmpeg | `strip/<素材>-<修改时间>-t<间隔毫秒>/<第几张>.jpg`（先写临时文件再改名，取到一半被结束不会留下半张；临时文件名每次不一样，同一张同时有两次在取时各写各的） |
| `library_waveform {id, n, from?, to?}` → n 个 0..1 | 不带范围照旧（整条的 n 个峰值，剪辑面板和素材卡片在用）。带范围：整条声音边解码边算成每秒 50 个峰值、一个字节一个（一小时 18 万字节），要哪一段、多少根都从里面取；按整条的最大值归一化，放大以后和全长时是同一个比例 | `wave/<素材>-<修改时间>-r50.bin` |

- **取消**（小图）：`lane` 是「谁在要」（页面上每条时间轴一个名字）。同一个 lane 又来了新的请求，上一次里还没开始取的不再取，上一次回 `CANCELLED`；`n = 0` 只是说「这个 lane 不要了」（时间轴卸掉时发）。
  已经起来的那几个 ffmpeg 让它取完（一张零点几秒，取完进缓存）。不带 lane 的请求不会被别人取消。
- 同一时间只读一条素材的关键帧、只算一条的波形（时间轴刚打开时几个请求一起来，不重复读同一个文件）。
- 实测（一小时的片子：上面那条循环拼 5 遍，61 分钟、1.86 GB，Apple Silicon，文件刚写完、在系统的缓存里）：关键帧 4985 个，第一次 0.43 秒，之后 3 毫秒；
  全长 12 张小图第一次 0.17 秒，放大到 5 分钟、12 秒各 0.16–0.17 秒，取过的 1 毫秒；波形第一次 2.8 秒（整条解码），之后任何一段 2 毫秒。12 分钟那条：关键帧 0.16 秒，波形 0.6 秒。
- 命令都进 `captae-api`，见 16.3。主人都能调；配对过的手机（1.0 第 4 阶段）能读写剪辑方案、读关键帧和波形，导出和时间轴的小图走 `captae-remote` 自己不带路径的那几条（第 18 节）。`ffmpeg::strip_frames`、`ffmpeg::peaks`、`ffmpeg::scan` 没动。

### 6.3 搜画面（`vision/`、`ops/vision.rs`，2026-12-03，1.0 第 2 阶段）

在素材库的搜索框里写一句话（中文、英文），找出画面里有它的镜头和图片。只在本机算，画面不发给任何服务。
做法是维护者本机的验证 S2 定的（`work/1.0/spikes/s2/RESULT.md`：型号、精度、`ort` 的坑、分词、减平均向量、抽帧、量化、下限都是量出来的），代码里每个文件开头写着对应哪一节。

- **模型**：SigLIP 2 base（patch16，224，多语言，Google，Apache-2.0），图、文两个塔的 ONNX 加分词器，用到时才下载。
  **精度按平台选**（`vision::Precision`，见下面「各平台用哪种精度」）：macOS 用 int8 的（共 412 MB），Linux、Windows 用 fp16 的（共 785 MB）。
  Rust 里用 `ort`（ONNX Runtime 的封装）在 CPU 上算，4 线程：macOS 上 int8 的图片塔每帧 28 毫秒、内存约 200 MB，文字塔每条查询 10–14 毫秒。
  三处照 S2 配：建会话时 `with_auto_device(PreferCPU)`（不然 `ort` 在 Mac 上悄悄走 CoreML，慢一倍、文字塔内存 7.6 GB，不报错）；
  不开 `ort` 的 `tracing` 特性、关遥测；模型存成外部数据格式（文字塔内存 858 → 361 MB）。两个塔各自用到时才加载，闲了 10 分钟放掉。
  **怎么链接**：macOS 用 `ort` 预编译的静态库（ONNX Runtime 1.31.0，编译时下载并核对）；Linux、Windows 运行时按完整路径加载官方的动态库
  （`vision/runtime.rs`，依次找环境变量 `CAPTAE_ORT_DYLIB`、程序旁边、附带程序的目录、数据目录的 `models/vision/runtime/`）：`ort` 的静态库要 glibc 2.38，
  Ubuntu 22.04（2.35）链接不上；Windows 的 System32 里有一个系统自带的旧 `onnxruntime.dll`，按名字找会加载到它。找不到库时状态里 `available` 是假的，界面上不出现搜画面。
  **安装包带着这个库**（2026-12-03，来源和校验值见 `licenses/onnxruntime/SOURCE.md`，打包见 14.7）：Linux 的 deb 和 AppImage 在 `/usr/lib/Captae/libonnxruntime.so.1.32.0`
  （桌面端 `/usr/bin/captae-desktop` 找 `../lib/Captae`，命令行 `/usr/lib/Captae/captae` 找自己旁边），Windows 在安装目录的 `lib\onnxruntime.dll`
  （不放根上：程序所在的目录排在 Windows 找 DLL 的顺序最前面，放在那里别的按名字找 `onnxruntime.dll` 的东西会拿到它）。`runtime.rs` 原来就找这两处，没有改。
  AppImage 版拷到数据目录 `host/` 的那份命令行（14.3）旁边没有这个库，桌面端没开时它搜不了画面。
  **所以 1.0 的最低系统是 macOS 12.3**（2026-12-03 从 12.0 提上来）。按 12.0 编的话 12.0–12.2 上起不来（推出来的，没有老系统可试）：`ort` 的静态库是按 13.4 编的，带进来 18 个 libc++ 里 12.3 才有的符号（`<sstream>`、`<fstream>` 的显式实例化），硬引用；
  12.3 以上没有发现缺的。细节和几种改法在维护者本机的 `work/1.0/p2/d/RESULT.md`。
- **各平台用哪种精度**（2026-12-03 量的，脚本和原始输出在维护者本机的 `work/1.0/p2/merge/int8check/`）。同一个脚本（官方 ONNX Runtime 1.32.0，同样 6 张照片、6 句话），
  各精度的向量对同一台机器上 fp32 的余弦：

  | 机器 | 图片塔 int8 | 文字塔 int8 | 图片塔 fp16 | 图片塔每帧 fp32 / fp16 | 文字塔每条 fp32 / fp16 |
  |---|---|---|---|---|---|
  | Mac（Apple M5 Max，arm64） | 0.986–0.998 | 0.994–0.999 | 1.000 | 30 / 34 毫秒（int8 25） | 13 / 12 毫秒（int8 9） |
  | Docker 里的 Linux arm64 | **0.66–0.91** | 0.955–0.988 | 0.9996 以上 | 91 / 128（虚拟机） | 32 / 63 |
  | Linux x86_64 真机（Xeon，AVX2） | **0.65–0.91** | 0.955–0.988 | 1.000 | 117 / 132 | 71 / 89 |
  | Windows x64 真机（Xeon，AVX-512 VNNI） | **0.64–0.91** | 0.955–0.988 | 没量 | 没量 | 没量 |

  **int8 的模型只在 macOS 上算得对。** 别的平台上图片向量偏到 0.65–0.91，建出来的索引搜不出东西（Linux 上对的那一帧只有 0.071，下限是 0.165）；不报错、不提示。
  Mac 上优化后存下来的 int8 模型拿到 Linux 上算还是 0.66，关掉图优化时 Mac 上也是 0.64，所以差别出在运行库算那几个量化算子的那一步，带一份预先优化好的模型救不了；
  为什么只有 Mac 上对，没有查到底。uint8 的那一版在哪都不准；q4、q4f16、bnb4 在 0.96–0.98，而且慢。
  所以：**macOS 照旧用 int8**（S2 和第 2 阶段 C 的命中率都是在它上面量的，快、小）；**Linux、Windows 用 fp16**（图片塔 186 MB、文字塔 565 MB，加分词器共 785 MB；
  fp32 要下 1.5 GB，只快一到三成，不值得）。环境变量 `CAPTAE_VISION_PRECISION=int8|fp16` 可以强制选（测试和排查用，整个进程里只定一次）。
  fp16 这一套自己站得住的几样（都在下面各条里）：自己的平均向量、S2 测试集上重算的命中率和两道门、内存和速度、改存外部数据。
  **换一批图再量的**（同一天下午，`fp16check.py`：60 张公开照片，每张原样、压暗到 15%、低反差三个样子共 180 张，12 句话；对同一台机器上的 fp32）：

  | 机器 | 图片 fp16：最小 / 低于 0.99 的张数 / 图文分数最多差 | 图片 int8：最小 / 第 5 百分位 / 图文分数最多差 |
  |---|---|---|
  | 这台 Mac（arm64） | 1.0000 / 0 / 0.0004 | 0.9514 / 0.9761 / 0.021 |
  | Linux x86_64 真机（AVX2） | 1.0000 / 0 / 0.0003 | 0.596 / 0.670 / 0.117 |
  | Windows x64 真机（AVX-512） | 1.0000 / 0 / 0.0003 | 0.593 / 0.674 / 0.124 |
  | Docker 的 Linux arm64 | 0.9727 / 13 / 0.027 | 0.614 / 0.674 / 0.126 |

  读法：x86_64 的 Linux、Windows 上 fp16 和 fp32 一模一样，int8 整个不对。Linux arm64 上 fp16 有的图会偏（低反差的最厉害），偏的程度和 macOS 上的 int8 差不多，
  命中率、两道门、自检在上面都正常，所以 `fp16_embeddings_match_python` 在 Linux arm64 上的线是 0.97（和 int8 那条一样），别处 0.99；
  Linux arm64 只有服务器镜像的 `full` 变体会用到。macOS 上 int8 在压暗的画面上偏得比亮的多（最小 0.951，亮的 0.970），S2 的测试集里暗的画面少，
  在真素材库上重量命中率时要带上夜景、暗场；到时候不够好的话 macOS 也换 fp16（代价：多下 373 MB，两个塔都加载着时内存 1.4 GB 对 0.8 GB）。
  **没验证到的**：x86_64 的 Mac：**Intel 版没有搜画面**。`ort` 没有 x86_64-apple-darwin 的预编译库（编译直接失败），微软从 1.24 起也不出这个平台的动态库，而这里要 1.31 以上（`api-31`）。
  所以 Intel 版和 Linux、Windows 一样编成运行时加载，安装包里不带库，`runtime_available` 是假，界面和 MCP 上都不出现搜画面。自己从源码编一份 `libonnxruntime.dylib` 放到 `vision/runtime.rs` 找的地方就能用，走 fp16（int8 在上面对不对没量过）；
  老一些的 Apple 芯片（没有 `i8mm` 的 M1）上 int8 的数。
- **模型自检**（`vision/selfcheck.rs`）：有了上面这件事，模型下好（和改存好）以后、第一次用之前，先拿程序里自带的固定输入各算一遍：四张在代码里画出来的图
  （只用整数算，各平台逐字节相同，不带图片文件：色块风景、像软件界面的、夜里的一排楼、高反差的图形）和四句话（中英各两句），和随程序带的参考向量比
  （`vision/data/selfcheck_fp32.f32`，fp32 的模型在 macOS 上算的）。**两条线**：图片向量的最小余弦不低于 0.95、文字向量的不低于 0.98 才算过。量到的：

  | 这几个固定输入上的最小余弦 | 图片 | 文字 |
  |---|---|---|
  | macOS，int8（对的） | 0.9859 | 0.9969 |
  | macOS，fp16（对的） | 1.0000 | 1.0000 |
  | Linux arm64，fp16（对的） | 0.9947 | 1.0000 |
  | Linux arm64，int8（**不对的**） | 0.8463（四张里最高的一张 0.9056） | 0.9296 |
  | 权重文件坏了三分之一的（不对的） | 0.23–0.43 | 0.80 |

  图片的线离对的那一边 0.036、离不对的 0.10；文字的线离对的 0.017、离不对的 0.05（文字偏到 0.93–0.98 时图文分数会差到 0.05，和两道门的数一个量级，不能放过）。
  没过就判这台电脑上这种精度算不对：状态里多一句 `model.unusable`（「模型自检没过（图片 …，文字 …）」），**不建索引、不出画面结果**，标题和字幕照常能搜；
  界面上用现成的那一行状态和设置里的小字说明（「搜画面在这台电脑上用不了：{原因}」）。
  结论记在模型目录的 `selfcheck.json`（连同精度、运行库自己报的那一行版本和编译信息、系统和 CPU 架构、模型是什么时候放到位的、自检本身的版本）：
  这些都没变就只是读这个小文件，不重算；换了运行库（更新 Captae）、换了精度、重新下了模型、数据目录搬到别的系统上才重做。要算的时候两个塔都要加载，约 1 秒。
  什么时候做：模型刚下好时；后台队列开始看素材之前；命令行、MCP 的进程第一次搜画面之前。模型加载不了这类「没做成」不记到文件里（状态里说「模型自检没做成：…」），下次启动再试。
  这样哪天 macOS 上的运行库换了版本、int8 也算不对了，是一句说明，不是悄悄搜不出东西。**没做的**：macOS 上 int8 没过自检时自动改下 fp16（现在只说明，要换得设环境变量）。
- **特性开关**：算向量的部分（`ort`、`tokenizers`、`image`）在核心库的 `vision` 特性后面，默认开（桌面端、命令行）；手机端、`default-features = false` 的 `captae-api`、`captae-remote` 不开。
  不开时 `vision` 模块照样编（表、队列、查询的算术都不依赖它），只是 `available` 为假。
- **模型从哪下**（`vision/manifest.rs`）：编进程序的一份清单 `vision/manifest.json`（文件名、大小、SHA-256、地址），地址只写在这一处。
  清单里**两种精度各一组文件**（`sets`；同一个仓库、同一个提交，分词器两组里是同一个文件），程序按精度取一组；SHA-256 是本机下到的文件自己算的，和 Hugging Face 接口公布的摘要对过。
  模型目录里的文件名带着精度（`vision_model_fp16.onnx`），`ready.json` 记着是哪种，换了精度要重新下。
  这一阶段指向 Hugging Face 上现成的转换版 `onnx-community/siglip2-base-patch16-224-ONNX`，钉在提交 `ba1f3b0`；正式发布要换成自己导出、放自己的下载地址的（那份转换版仓库页没写许可、没有转换记录），到时候只改这个 JSON。
  环境变量 `CAPTAE_VISION_MANIFEST` 可以指到另一份清单（本机文件或 http(s) 地址；可以带几组、也可以只有一组，里面没有现在这种精度的那一组就拒绝）。
  逐个文件下到 `<数据目录>/models/vision/dl/<名字>.part`，断了带 `Range` 接着下（最多再试 3 次），下完核对大小和 SHA-256（对不上删掉报错），能取消（下到一半的留着，下次接着下）；
  走 `Core::http()`（跟着代理设置）。全部核对过以后把两个 .onnx 改存成外部数据格式（`vision/external.rs`：照 protobuf 的线格式自己改，只动 `graph.initializer` 里 1 KB 以上的 `raw_data`，
  一边读一边写；和原来的单文件模型算出来的一位不差，int8、fp16 都试过：fp16 的权重也是 `raw_data`），最后写 `ready.json`，有它才算模型在。
- **抽帧**（`vision/frames.rs`）：每秒 4 帧、缩到 160 宽扫一遍，变化分数 ≥ 0.25 算换镜头（和 `ffmpeg::scan` 同一个思路，另写了一份，那个函数「发给 AI」在用、没动）。
  每个镜头一帧（换镜头后 0.5 秒和中点之间取靠前的，不长的镜头取中点）；**镜头超过 30 秒的每 30 秒补一帧**（只按镜头抽，屏幕录制、讲课这类长镜头会漏，前 5 命中率从 93% 掉到 80%）；
  太黑太白的换成同一个镜头里最近的正常画面。每条素材最多 480 帧（= 4 小时 × 每 30 秒一帧：4 小时以内的视频均匀挑完以后至少还有量过命中率的那个密度），多了按时间均匀挑。
  图片素材一张图就是一帧（先让 ffmpeg 转成 JPEG，webp、heic、avif 都走这条路）。
  截出来的帧是 360p 的 JPEG，留在 `<数据目录>/thumbs/frames/<素材编号>/<第几毫秒>.jpg`，搜索结果里的小图就是它（约 30 KB 一张）；素材删了以后队列空闲时清掉。
- **存储**（`vision/quant.rs`、`vision/store.rs`）：向量量化成 int8（每个向量除以自己的最大绝对值、乘 127、取整），一帧 772 字节（4 字节缩放系数 + 768 个 int8），存进素材库：
  `frame_vecs(asset_id, at_ms, kind, vec)`、`frame_assets(asset_id, model, state, frames, …)`（每条素材看过没有、用哪个型号看的）、`vision_meta`（开关、暂停、版本号）。
  素材删了外键连带删。`frame_assets.model` 记的是 `vision::model_tag()`（型号 / 精度 / 量化办法：macOS 上是 `siglip2-base-patch16-224/int8/q8-1`，
  Linux、Windows 上是 `siglip2-base-patch16-224/fp16/q8-1`）：换了其中哪一样，这个名字跟着换，旧向量不再参与查询、素材一条条重新看
  （int8 和 fp32 的图片塔算出来的向量余弦只有 0.98，不能混着比）。所以把素材库从 Mac 搬到 Windows 以后，画面会重新看一遍。
  表写成 `IF NOT EXISTS`，旧版 Captae 不认识这几张表也照样能读写。
- **后台队列**（`vision/index.rs`，`ops::background` 启动 45 秒后开始）：不另存队列，每次问素材库「还有哪些视频、图片没用现在的型号看过」，新入库的在前。
  所以新下载的自动排上（素材库事件把队列叫醒），已有的一条条补，退出重开接着做（看完一条存一条，看到一半的那条重来）。
  模型自检没过（或者还没核对过）时不看；模型在、开着时先自检。只在空闲时做：有下载在跑（`JobState::Run`）、有转换 / 剪辑 / 字幕这些后台任务在跑时让路，一条长视频看到一半时也是每帧看一眼。
  暂停、继续、关掉、重新来过都是 `vision_meta` 里的记号；读不了的素材（ffmpeg 读不了）记成没看成（`failed`），不卡住，「重新来过」时再试。
  不是这条素材的毛病的（文件这时不在：外接硬盘没插；对象存储取不回来、临时盘不够；模型起不来）记成 `later`：过一小时再排（`store::RETRY_LATER_MS`，排在从没看过的后面），
  进度里算看过（不然到不了头）。这些也记成没看成的话，硬盘没插时打开一次，几秒里没看过的素材全成了没看成，插回来也不会再看。
  看到一半点「重新来过」：正在看的那一条丢掉重来（`vision.epoch` 变了就停），它前半截截好的小图已经被清掉，不能当成看完存进去。
  开关没设过时：桌面端开（模型下了才真的开始看），**服务器模式（`Core::open_server`）关**（小 VPS 上建画面索引很吃 CPU）。
  状态变了发 `frame_index` 事件（下载模型时每 400 毫秒一次，看完一条素材一次）。
- **查询**（`vision/search.rs`、`vision::find`）：查询转小写、分词（截断、补齐到 64，不传掩码）、过文字塔，**减去同语言平均向量的一半再归一化**
  （中文查询的向量里九成是「这是一段中文」这个共同成分，正好和「画面里有汉字」对得上，不减的话搜「有猫的镜头」排第一的是正在打中文字的编辑器）。
  平均向量随应用带，**每种精度各两个**（`vision/data/mean_zh_int8.f32`、`mean_en_int8.f32`、`mean_zh_fp16.f32`、`mean_en_fp16.f32`：`data/bank.txt` 里 60 对和测试无关的中英短语
  过这种精度的文字塔取平均；两套各用各的，int8 的那套和 fp16 的最大差 0.004、余弦 0.9994；有模型时测试会重算对照），
  有汉字用中文的、否则用英文的（日、韩和另外 5 种界面语言这一阶段没有自己的，没验证）。
  帧的向量全读进内存逐个算（素材库里的版本号 `gen` 变了才重读；`frame_vecs` 每插、每删一行由触发器加一，外键连带删的也算）：查询也量化成 int8，整数点积再乘回两边的缩放系数。
  **两道门**：相似度下限（中文 0.12、英文 0.165），和「与第一名的分差 ≤ 0.04」；过了门的按素材分组，素材按各自最高分排，每条素材留分数最高的几帧（默认 6）、按时间排，多出来的只报数。
  这几个数是一处常量（`search.rs`，带出处），和型号、精度、α 绑定；S2 的测试集小、标注没人复核，要用更大的测试集重定。
  fp16 先用同一组数，在同一个测试集上重算过（见下面「实测」），表现和 int8 差不多，没有另定。
  英文基本做得到不凑数；**中文做不到**：显示的大约一半是对的，库里没有的东西偶尔也出几张沾边的。所以界面上这一组叫「画面相近的」，标题旁边一直写着「不一定都对」，不显示分数；
  三组（标题和标签、字幕里说到的、画面相近的）分开返回、分开显示，不在后端合并排序。
- **命令**（`ops/vision.rs`，登记在 `captae-api`，见第 16 节）：`library_frames_search`（q、kind、per；回 `{status, total, groups: [{asset, hits: [{at, thumb, score}], more}]}`，
  模型没下、开关关着、还没看完、模型自检没过都不报错，`status` 说明原因）、`frame_index_status`、`frame_index_set`（action：enable / pause 带 `on`，download、cancel、delete、rebuild）。
  手机（`Lan`）只能调搜画面这一条，回去的素材里没有电脑上的路径、每一帧去掉小图的路径（手机要小图得另加按「素材编号 + 第几毫秒」取的接口，这一阶段没有）。
- **界面**（`pages/library/FrameHits.tsx`、`dialogs/SettingsEngine.tsx` 的 `SearchSettings`）：骨架是设计稿定的，这一阶段只接真数据。状态跟着 `frame_index` 事件走；
  模型刚下好、又看完了几条素材时隔 1.5 秒重搜一次。点一张小图在右栏的小预览里从那一秒播。`available` 为假时这一组和设置里的「搜索」都不出现。
  `model.unusable` 有值（模型自检没过）时：这一组的位置上是一行说明、没有按钮，设置里「模型」那一行的小字换成同一句，下面「看过的素材」「重新来过」两行不出，「删掉模型」照旧。
- **AI 助手**：`search_frames`（q、type、per、limit；回 `{frames, items, results: [{item, frames: [{at, score, image}], more_frames}], note?}`），模型没下、开关关着、还没看完、模型自检没过时 `note` 里用一句英文说明，不报错。
  桌面端没开时在 MCP 的进程里自己加载文字塔来算（读的是同一个素材库）。
- **实测**（2026-12-03，Apple M5 Max）：S2 的测试集（498 帧、56 条查询）在正式实现上重算，主集前 1 / 前 5：中文 80% / 87%，英文 93% / 100%，和 S2 一样；
  量化前后分数最大差 0.0049。两道门：中文和 S2 一样（没答案的 8 条挡掉 7 条，漏「滑雪的人」）；英文挡掉 7 条，S2 是 8 条：「煎鸡蛋」S2 拿没量化的向量量是 0.164，量化以后是 0.168，刚好越过 0.165 的下限
  （两边本来只隔 0.005，和量化误差一样大；数没改，等更大的测试集一起重定）。
  测试版桌面端里 45 条素材（39 条视频共 170 分钟、6 张图）：910 帧，建完一共 503 秒，平均每分钟视频 3 秒、每帧 0.55 秒（大头是 ffmpeg 一帧一帧定位截图，算向量只占 28 毫秒；一条 28 分钟的讲课视频 62 秒）；
  910 帧时一次查询连同界面往返约 50 毫秒（打分加过门 0.01 毫秒，文字塔 10 毫秒，其余是读状态、读素材、调试版的分词）。
- **fp16 的实测**（2026-12-03；同一个测试集、同一组两道门的数，`eval_tests.rs` 两种精度各一条）：

  | | int8（macOS） | fp16（macOS） | fp16（Docker 的 Linux arm64） |
  |---|---|---|---|
  | 主集 15 对，中文 前 1 / 前 5 | 12/15、13/15（80% / 87%） | 12/15、13/15（80% / 87%） | 13/15、13/15（87% / 87%） |
  | 主集 15 对，英文 前 1 / 前 5 | 14/15、15/15（93% / 100%） | 14/15、15/15 | 14/15、15/15 |
  | 全部 20 对，中文；英文 | 16/20、18/20；18/20、20/20 | 16/20、18/20；18/20、20/20 | 17/20、18/20；18/20、20/20 |
  | 中文：没答案的 8 条 | 挡掉 7 条，漏「滑雪的人」0.146 | 挡掉 7 条，漏「滑雪的人」0.158 | 挡掉 7 条，漏「滑雪的人」0.157 |
  | 中文：有答案的 20 条 | 下限留下 19 条；两道门 18 条，平均 9.7 张，对的 52% | 19 条；18 条，10.8 张，49% | 19 条；18 条，10.2 张，51% |
  | 英文：没答案的 8 条 | 挡掉 7 条，漏「frying an egg」0.168 | **8 条全挡掉**（最高 0.163） | 8 条全挡掉（最高 0.160） |
  | 英文：有答案的 20 条 | 20 条；20 条，4.0 张，98% | 20 条；20 条，4.3 张，97% | 20 条；20 条，4.2 张，96% |
  | 量化前后分数最大差 | 0.0049 | 0.0050 | 0.0058 |

  fp16 下两道门的表现和 int8 差不多（英文还好一条：有答案的最低 0.169、没答案的最高 0.163，正好分在 0.165 两边），所以下限和分差用同一组数，没有另提建议。
  没进前 5 的还是那两条（「白板上写字」「幻灯片上有柱状图」）。
  **内存和速度**（`model.rs` 的 `bench`，每种配置一个干净的进程，模型都是改存成外部数据的；图片塔每帧含解码和缩放，文字塔含分词器；机器同时在做别的事，只当量级）：

  | | macOS（M5 Max，静态 1.31.0）图片塔 / 文字塔 / 两个都加载 | Docker 的 Linux arm64（官方 1.32.0）图片塔 / 文字塔 / 两个都加载 |
  |---|---|---|
  | int8 内存（最高） | 179 / 688 / 830 MB | 169 / 515 / 668 MB |
  | fp16 内存 | 484 / 941 / 1380 MB | **256 / 540 / 763 MB** |
  | fp32 内存 | 450 / 949 / 1361 MB | 429 / 515 / 929 MB |
  | int8 每帧 / 每条查询 | 35 / 12 毫秒 | 35–43 / 10–11 毫秒（但算不对） |
  | fp16 每帧 / 每条查询 | 57–59 / 19–20 毫秒 | **169–178 / 68–95 毫秒** |
  | fp32 每帧 / 每条查询 | 45–46 / 15–16 毫秒 | 111–125 / 37–42 毫秒 |

  fp16 在 Linux 上两个塔都加载着是 763 MB，比 fp32（929 MB）还少，和那里的 int8（668 MB）差不多，所以没有因为内存改用 fp32；它比 fp32 慢：这个虚拟机里图片塔慢四到六成、文字塔慢六成到一倍多
  （x86_64 真机上是一到三成，见上面的表）。不改存外部数据时 fp16 的文字塔在 Linux 上最高 1115 MB（改存以后 540 MB），在 macOS 上 2226 MB（改存以后 941 MB）：
  改存对 fp16 一样管用，自己写的改法和 S2 用 Python 改的占的内存一样。macOS 上的数比 S2 报的大（S2：文字塔改存以后 fp32 538 MB、int8 361 MB，不含分词器的 175 MB），
  两边量法不一样，这里的和第 2 阶段 C 在真窗口里看到的（两个 int8 的塔加载着 782 MB）对得上。
  **建索引**（真的流程：ffmpeg 扫镜头、一帧一帧截图、图片塔、存库；三条视频共 55 分钟、262 帧，`index.rs` 的 `index_timing`）：
  Docker 的 Linux arm64 上 fp16 一共 144 秒，每帧 0.55 秒，**一小时视频大约两分半**；同样三条在 macOS 上 int8 是 65 秒（每帧 0.25 秒，一小时约 70 秒）。
  大头仍然是 ffmpeg 截图，算向量每帧 0.17 秒。模型自检在那上面 2.9 秒（macOS 0.9 秒）。
- **体积**（2026-12-03，macOS arm64 的发布版命令行，带和不带 `vision` 各编一次）：去掉符号以后 39.0 MB 对 18.1 MB，多 20.9 MB（gzip 以后多约 8 MB），
  几乎都是静态链接进来的 ONNX Runtime（预编译库里连 CoreML 的部分也带着，没有用）。桌面端的程序多出来的也是这么多。
  Linux、Windows 带的动态库：x86_64 的 `libonnxruntime.so.1.32.0` 34.8 MB（gzip 以后 13.1 MB，deb 大这么多；zstd 以后 10.4 MB，AppImage 大这么多），
  `onnxruntime.dll` 22.7 MB（xz 以后 5.4 MB，NSIS 安装程序大约大这么多，没实际打过）；arm64 的 27.2 MB（实际打出来的 deb 259.4 MB、AppImage 320.2 MB）。
- **运行库加载不了**（2026-12-18，Devin 的 Windows Server 2022 实测）：`onnxruntime.dll` 依赖微软 VC++ 运行库，安装程序不带。缺它时加载只报「LoadLibraryExW failed」，
  原来「运行库在不在」用的是「加载成功没有」，一失败设置里整个「搜索」组就藏了，素材库搜画面也什么都不说。现在（`model::runtime_available`）只看库文件在不在；
  加载失败算「在、但用不了」，状态的 `unusable` 写原因：系统目录里缺 `vcruntime140.dll`、`vcruntime140_1.dll`、`msvcp140.dll` 之一时说去装运行库、装好重开（带下载地址，同语音识别），
  不缺时带加载的原文（`model::load_failure`）；这种原因原样显示，不套「模型自检没做成」。运行库一个进程只加载一次，所以要重开。
- **没做的**：批量截帧（一次 ffmpeg 截多帧，建索引能快几倍）；按相似度留帧；CoreML / 显卡加速；中英以外语言的平均向量；手机上显示小图的接口；
  Linux x86_64、Windows 真机上 fp16 的验证（带 `CAPTAE_TEST_VISION_REQUIRE=1` 执行 `vision::` 的测试、内存和速度）；x86_64 的 Mac 上 int8 对不对；
  macOS 上 int8 没过自检时自动改下 fp16；Linux、Windows 上的下载量比 macOS 大一倍（785 MB 对 412 MB），想小只能等哪天 int8 在这些平台上算得对。

### 6.4 加入 Apple Music（`music/`、`ops/music.rs`，2026-12-07 起）

把素材库里的一条（下载的视频、音频）加进 macOS「音乐」：歌名、歌手、专辑、年份、曲序、作曲、封面、纯文本歌词写进 MP4 标签，逐字时间存成 TTML。
只有 Mac 版有。计划、验证（S1–S4）和设计稿在维护者本机 `work/apple-music/`。这一节先写核心库（M1）；系统接口、界面、插件、AI 助手接上以后各自补。

- **Apple Music 不显示本地文件的同步歌词**（逐行、逐字都不显示，macOS 27 的手册照样这么写；往 `©lyr` 里写 LRC 会把时间戳原样显示出来）。
  所以「音乐」里只有纯文本歌词，逐字时间存在素材旁边的 `<素材名>.ttml`（Apple / AMLL 的写法，`ttml::MARK` 标明是 Captae 写的；同名的别人写的不覆盖，
  写到「名 (2).ttml」这类编号文件，下次认出上次自己写的那个接着用，不每加一次多一个）。内容先备好，真的加进「音乐」以后才写：
  没加成时不留，「改了再加」没成时上一次的那份还在；写不成不算这次失败（「音乐」里那首带着纯文本歌词）。
- **步骤**（`music::add`，任务种类 `music`，`Reporter::step` 报第几步）：准备（`music::prepare`：认歌、找歌词，结果存 `asset_cache` 的 `music_meta` 一天，这次结果不全的只存 10 分钟，见下一条）→
  准备文件（`media`：原来是 AAC 就换封装成 .m4a、不重新编码，别的编成 AAC 256k，macOS 用附带 ffmpeg 的 `aac_at`；音乐视频是 H.264 / HEVC + AAC 就换封装成 .m4v，否则转码）→
  对歌词时间（要对时才有，`align`，见下面「本机对歌词时间」；对不了、没对成就只放文字，选了「在本机对时间」的说明一句；
  外面给的、已经确认对得上的逐行时间，只是想再对到每个字的，没对成时照旧用逐行的）→ 写入歌曲信息（`tags`）→ 加进「音乐」（`host`）。
  文件放在「保存位置（没设是音乐 › Captae）/Apple Music/歌手 - 歌名.m4a」；「音乐」默认复制一份进自己的媒体文件夹，这时我们这份删掉；它直接用我们这份（或没说文件在哪）时留着。
  文件名从取名那一刻占到做完（`reserve_out`）：两条加入同时进行、歌名一样时（同一首歌的视频版和音频版），取名到 ffmpeg 建出文件之间只看盘上会取到同一个名字。
  **最后一步整个放在另起的 tokio 任务里做完**（交给「音乐」、留不留我们这份文件、写歌词文件、记下「加过了」），取消只是不再等它（加了一半不能撤回）。
  只另起交给「音乐」那一下的话，这一步被取消时准备好的文件马上被删、「音乐」还在读它，歌进了「音乐」，素材上却没有「加过了」
  （界面上这一步「停止」是灰的，但取消是异步的，上一步快结束时点的到这里才生效）。
  记录存 `asset_cache` 的 `music`（persistent ID、形式、歌名、歌词精度、TTML 位置）；在「音乐」里删掉了就当没加过。
- **弹窗和加入用同一份认歌结果**：加入时 `music_meta` 里存着就用它，不管过没过期，那是弹窗里看过、确认过的一份；在这里悄悄重认的话，网不通时加进去的会和看到的不一样（歌词没了、剪前后失效），也不报错。
  **哪些算「这次结果不全」**（只存 10 分钟，过后可以再认；都是一时出错，不是「查了没有」）：找歌词的两家有一家没查成（网络出错；LRCLIB 一时不让查；AMLL 的索引没取到、只按编号找过）；
  Shazam 有的段认两次都报错、最后又没认出来；iTunes 查这首歌出错（缺专辑、曲序、原曲时长，剪前后也跟着用不了）。
- **为什么认歌和加入要在桌面端进程里做**（`music::host::MusicHost`，桌面端启动时 `set_host`，照 `webpage::set_reader` 的先例）：系统问「是否允许控制『音乐』」时算在发 Apple 事件的那个进程头上；
  ShazamKit 按 App ID 认身份，没开通的标识、本地签名一律报 202（S1）。命令行、MCP 在桌面端开着时转给桌面端，没开时 `ops::music::host` 报「打开 Captae 再试」；别的系统报「只有 Mac 版能用」。
- **认歌**（`identify`）：ShazamKit 认 8 段（5% 到 95% 之间等距，每段 **10 秒**：ShazamKit 的签名最长 12 秒，切出来 12.0003 秒的报 201），两段以上认成同一首才算（按歌名 + 歌手，不按编号）。
  再用 iTunes 查询补专辑、曲序、碟号、年份、流派、1400 像素封面（`artworkUrl100` 换成 `1400x1400bb`）。**地区按界面语言选**：中文界面先查中国区（查不到再台湾、香港区），日文日本区，韩文韩国区，
  然后系统的地区、us（美国区回「Sunny Day / Jay Chou」，中国区回「晴天 / 周杰伦」；这台 Mac 的系统地区是美国、界面是中文，实测过）。
  一个地区出错（一时限流）接着试后面的地区；都没查到、其中有出错的才算这次没查成。
  后面的地区查到的设法换成第一个地区的同一首（`identify::prefer_first`）：Shazam 给的编号常是别的地区的发行（晴天给的是香港区的 1721464906，中国区查不到，只好用「周杰倫 / 葉惠美」），
  iTunes 的搜索对中国区又一律回空；所以拿这个编号先去第一个地区查，不行就在后面的地区（最多两个）按「歌手 歌名」搜时长差 2 秒以内的同一首（同一张专辑、歌名一模一样的排前面），
  搜到的编号一次拿去第一个地区查（晴天换成 535824738「周杰伦 / 叶惠美」；Rolling in the Deep 的《21》只在美国区有那个编号，换成中国区《21》的 403037877，不是先列出来的单曲版）。
  这样搜着换来的只用它的名字、专辑的写法，时长留原来那一首的：时间对应是照 Shazam 认出来的那一首画的，两个发行的时长能差到 2 秒，拿换来的去算「歌到哪结束」会把结尾多剪掉一截。
  作曲按 ISRC 查 MusicBrainz（录音 → 作品 → composer / writer，每秒最多一次请求，尽力而为）。认出来的和视频标题差得很远、按标题能搜到时长对得上的歌时用按标题搜到的（「たぶん」被认成英文版）。
  认不出按标题搜：`title::guess` 拆标题（《》「」【】、「 - 」「|」，87 条真实标题的例子在 `title_cases.json`），搜 iTunes、再搜 MusicBrainz，两种顺序都试（拆标题时歌手歌名可能反了）。
- **歌词**（`lyrics`）：AMLL TTML 歌词库（逐音节、人工校对，索引 `am-lyrics/index.jsonl` 缓存在 `<数据目录>/cache/`，一天最多更新一次，带 ETag；按 Apple Music 编号列表 → ISRC → 歌名 + 歌手对，
  对上后核对 TTML 里的歌名，按 ISRC 对上的不核对；索引 4 MB 多，给 3 分钟，还是取不到时按 Apple Music 编号直接取 `am-lyrics/<编号>.ttml`、核对歌名）→ LRCLIB（`/api/get`，找不到 `/api/search` 按时长 ±2 秒挑；取 lyricsfile / LRC / 纯文本里最细的；**不信 `hasWordSync`**，中文歌常常一行一个「词」，按内容判断精度）。
  只用合规、免费的来源；请求带 `User-Agent: Captae/<版本> (<仓库地址>)`。
- **时间对应**（`offset`）：歌词库的时间按原曲标，MV 前面常多一段、中间或结尾剪过。每段的偏移 = 在这段音频里的位置 − 在原曲里的位置，相邻差 0.3 秒以内归一组；
  夹在同一组中间的单独一段丢掉（副歌重复认错），别处单独一段的地方当不确定；偏移变回前面某一组的（Rolling in the Deep 的 MV 实测 4.94 → −0.14 → 4.94）整个不信。
  只有 Shazam 认出来、对应画得出来才信外面的时间（`music::fit`）：一组就整份平移；几组各挪各的；有落在不确定地方的行在本机只对那几行（对不了整份只当文字，见下面「本机对歌词时间」）。
  到原曲结尾的那一组 `to` 是无穷大，存 JSON 时写成 null（`offset::inf`）。
- **剪掉前后多出来的**（`music::trim_of`，用户 12-07 定的，默认开）：只要音频、Shazam 认出来、开头那组从原曲 0 开始、结尾那组到原曲结尾时，留「歌在这段音频里的范围」前后各多 0.5 秒，多出来不到 1 秒的不剪；中间剪过的不动；音乐视频不剪。
- **标签**（`tags`，lofty）：`©nam ©ART aART ©alb ©day ©gen ©wrt ©lyr ©cmt ©too covr rtng`、ISRC（`----:com.apple.iTunes:ISRC`）。
  `trkn`（8 字节）、`disk`（6 字节）、`stik`（1 字节，1 音乐 / 6 音乐视频）自己按 iTunes 的格式写：lofty 写的 trkn 只有 6 字节，ffmpeg 读得出、「音乐」读成 0；它的 SignedInteger 写 4 字节，「音乐」只读第一个字节。
- **测试**：`music::*` 的单元测试不联网（准备好的结果直接放进缓存，假的 `MusicHost` 在 `host::fake`）；`live_*` 设 `CAPTAE_TEST_NET=1` 才跑，用维护者本机的测试歌曲和 S1 的认歌小程序走真的 Shazam、iTunes、AMLL、LRCLIB、MusicBrainz，
  做出来的文件在 macOS 27 虚拟机的「音乐」里核对过（歌名、歌手、专辑、年份、曲序、作曲、封面、纯文本歌词都读得出）。
#### 系统接口（`apps/desktop/src-tauri/src/music_mac.rs`、`music_mac.m`、`music_cmds.rs`，M2，2026-12-07）

桌面端启动时 `music::host::set_host(music_mac::Host)`（只在 macOS 编）。一小块 Objective-C（`music_mac.m`，照播放器 `player/native.m` 的写法由 `build.rs` 用 `cc` 编、链接 ShazamKit、AVFoundation、AppKit、CoreServices）
做认歌、查权限、在后台打开「音乐」；加入、查有没有、显示走 `osascript` 子进程。这几件都会等（联网、等用户点、等「音乐」起来），一律在 tokio 的阻塞线程或子进程里，不占 Tauri 的主线程。
- **认歌**：`AVAudioFile` 读核心库切好的 WAV，每次 8192 帧 `appendBuffer` 进 `SHSignatureGenerator`，`SHSession` 的 delegate 等结果（最多 30 秒）。没认出回 `Ok(None)`；有错误（偶尔的 202）回 `Err`，核心库重试一次。
  没用 `objc2-shazam-kit`：要自己定义 delegate 类，Objective-C 写二十几行就够，也不多一个依赖。
- **权限**：`AEDeterminePermissionToAutomateTarget`（目标「音乐」，事件类和编号都是通配）。0 → 已允许，-1743 → 没允许，-1744（没问过）、-600（「音乐」没开，查不了）→ 「没问过」。
  平时不弹窗地查（弹窗、设置用）。**加入时**先 `launch`（`NSWorkspace` 后台打开、`activates = NO`，等查权限不再是 -600），还没问过就在阻塞线程里用同一个函数带 `askUserIfNeeded` 弹系统窗口、等用户点（最多 10 分钟），
  等的这段不算在 Apple 事件的超时里。核心库在这之前把任务标成 `wait: "perm"`（`TaskStatus` 新字段，`Reporter::wait`），回来清掉；`MusicHost::launch` 是为了这个加的（「音乐」没开时查不出权限，会错标）。
- **Apple 事件**：`osascript -e <脚本> <参数…>`，文件路径、播放列表名、persistent ID 用 `on run argv` 当参数传，不拼进脚本（中文、引号、反斜杠都不用转义，也不会被当成脚本）。
  S2 定的：子进程的权限算在 Captae 头上；NSAppleScript 只能在主线程用、「音乐」没开时一次 1.7 秒，会卡窗口。加入的脚本：没有「Captae」播放列表就建，先 `add` 进资料库，
  不在播放列表里才 `duplicate` 进去（内容一样的文件「音乐」返回原来那首，直接 `add … to user playlist` 会在播放列表里重复一项，虚拟机里实测过）；
  读回 persistent ID、`location`（读不到留空，核心库就不删我们那份）、`media kind`；音乐视频不是 `music video` 就改过来。输出三项用 ASCII 31 隔开。
  `location` 换成路径（`POSIX path of`）要在 `tell` 外面做：写在里面会被当成发给「音乐」的命令，报 -1728，结果是我们那份白留一份。
  「音乐」认「同一首」不只看文件字节：只换了封面再加，它照样返回原来那首、封面不换（虚拟机里实测）；改了歌名才是新的一首。
  **每个 Apple 事件都带超时**（`with timeout of … seconds`：加入 120 秒，查有没有、显示 20 秒；子进程再多等 15 秒还不结束就结束它）：「音乐」第一次打开时的欢迎窗口会让有的事件一直等下去（M1 在虚拟机里碰到的），
  超时（-1712）报「『音乐』没有回应：那边可能有窗口在等你处理」。-1743 回 `NotAllowed`（核心库改放进自动添加文件夹），-1728 / -1719（按 persistent ID 找不到）报「『音乐』里已经没有这一首了」。
  核心库「没加进『音乐』」那句把原因带上（任务的报错只取最外面一层，用 `context` 包的话这些说明用户看不到）。
  虚拟机里实测（macOS 27.2）：「音乐」弹着模态窗口（删歌时的「保留文件 / 移到废纸篓」）时，在「音乐」中显示 20 秒、加入 121 秒报出上面那句，不会一直等；
  这时候「音乐」每收到一个事件就再叠一个同样的窗口，客户端超时了的事件「音乐」关掉窗口后可能还会执行（所以加入脚本不让播放列表重复）。
  权限还没问过时，别的程序（不是先问过权限的）发的事件也会一直等到 -1712：系统窗口还挂着（M1 记的「欢迎窗口让事件卡住」，M2 在虚拟机里没再看到欢迎窗口，看到的是这个）。
- **查有没有**（`exists`，打开弹窗时核心库用来判断「加过了」还算不算）只是看看：「音乐」没开不去打开它、没被允许也不去问（不然一打开弹窗就弹系统窗口），查不了回 `Err`，核心库当作还在。
  **在「音乐」中显示**先后台打开「音乐」，再 `reveal` + `activate`。**打开系统设置**：`open x-apple.systempreferences:com.apple.preference.security?Privacy_Automation`。
- **自动添加文件夹**：`CFPreferencesCopyAppValue("media-folder-url", "com.apple.Music")`（`file://` 网址，%XX 换回来）后面接 `Automatically Add to Music.localized`；读不到用 `~/Music/Music/Media.localized/…`（`music_mac::auto_add_from`）。
- **权限说明和签名**：`Info.plist` 的 `NSAppleEventsUsageDescription`（原文「让 Captae 把下载的歌加进「音乐」」，`build.rs` 的 `KEYS` 生成 8 种语言的 InfoPlist.strings，原文和 `music_mac::APPLE_EVENTS_USAGE` 一样，测试核对）。
  `entitlements/app.plist` 写 `com.apple.security.automation.apple-events`，`scripts/sign-macos.sh` 签主程序时自动带上；`scripts/check-bundle.sh` 第 3 项核对签名里有这个授权、Info.plist 有这句说明
  （S2：漏了授权时发事件直接 -1743，不报错也不弹窗，用户永远等不到权限窗口）。ShazamKit 不用授权，靠 App ID 在开发者后台开通（`app.captae.desktop`、开发版的 `app.captae.dev`）。
- **命令**（`music_cmds.rs`，只在 macOS 编、`generate_handler!` 里带 `#[cfg]` 只在 macOS 注册，登记在 `captae-api` 的 `ELSEWHERE`）：`music_prepare {id, force?}`（本机的封面放行给页面读）、`task_music_add {id, opts}`、
  `music_reveal {id}`（素材编号，不是 persistent ID）、`music_permission`、`music_open_privacy`、`pick_image_file`（系统的选文件窗口，只列 ffmpeg 读得了的图片格式，选的放行给页面读；回路径或 null）。
- **实测**（要真的 ShazamKit 和「音乐」，单元测试做不了）：开发版要用团队的 Developer ID 证书签名、开 hardened runtime、带 `app.plist`（本地签名认歌一律 202、Apple 事件也不弹窗），在 macOS 27 虚拟机里走一遍；
  从外面驱动用调试版的 `<数据目录>/eval.js` 在主窗口里 `invoke` 这几条命令。做法和脚本在维护者本机 `work/apple-music/m2/`。

#### 本机对歌词时间（`music/align.rs`、`scripts/captae_align.py`，M3，2026-12-07）

做法和参数来自 S3（25 首歌、AMLL 人工校的逐音节时间当标准答案，维护者本机 `work/apple-music/spikes/s3/RESULT.md`），M3 的实测在 `work/apple-music/m3/RESULT.md`。

- **什么时候对**（`music::add` 里的 `Todo`）：歌词只有文字、选了「有时间就用」或「在本机对时间」→ 整份对；逐行时间又选了「在本机对到每个字」→ 拿逐行时间当窗口整份对；
  Shazam 的时间对应中间剪过、有的行落在不确定的地方（`music::fit_detail` 回 `Uncertain`）→ 只对那几行，别的行照外面的时间挪；
  没有 Shazam 的时间对应（按标题找到的、没认出来、关了 Shazam、对应画不出来，`Unverified`）→ 先用本机识别核对外面的时间（下一条）。
  对不了（没装语音识别）时，不确定的、没核对的整份只当文字（不出一半对一半错的歌词）；插件、AI 助手走 `auto`，只用已经装了的组件，不自己下载任何东西。
- **没有 Shazam 时核对外面的时间**（`align::verify`、`verify_shifts`）：识别整首、和歌词原文对，每行的偏移 = 识别求出的行开始 − 外面的行开始，按行的顺序相邻差 0.6 秒以内归一组
  （识别的行开始误差中位约 0.25 秒），3 行以上的组才信，夹在同一组中间的一小撮丢掉，两组之间的行不确定；做法和 Shazam 那套（`offset`）一样。
  对上的行照外面的时间平移（外面的是人校的，比本机对的准），不确定的行本机重新对；挪完行的顺序乱了就整个不信。
- **两个组件**：语音识别（已有，`<数据目录>/venv`，M3 起多装 `zhconv`）；「更准的对时间」（新，人声分离 demucs htdemucs + 精确对齐 Qwen3-ForcedAligner-0.6B，**一个组件**，单独的 `<数据目录>/venv-align`：
  qwen-asr 会把 huggingface_hub、tokenizers 降版本，放进语音识别的环境会互相弄坏）。S3：只用识别就能出逐字（中位 120–170 毫秒，约两成的行只给逐行）；
  精确对齐直接对整首混音不行，先分离人声再对，中文好 34%～47%，英文、日文只好 5%～16%，所以合成一个组件，说明写「主要让中文歌更准」。
- **一步一个进程**（`captae_align.py` 和 `captae_whisper.py` 一样 `include_str!` 编进程序、运行前写到数据目录、每行一个 JSON）：
  `separate`（装了新组件才有：44.1 kHz 立体声 → 16 kHz 人声，MPS，出错退回 CPU）→ `plan`（语音识别的环境里跑 faster-whisper：关 VAD、逐词时间、`condition_on_previous_text=False`、
  指定语言、中文给一句简体提示；先试 `device="mps"`（CTranslate2 4.9 的实验性后端），报错或识别出的字不到这几段歌词字数的一半就用 CPU 再识别一遍；
  识别出的字和歌词原文做动态规划求每行窗口（两张表各「歌词字数 × 识别出的字数」格，最多 1600 万格、约二十分钟的歌，再大的不做、照「没对成」处理：
  一小时的现场配几千行歌词要占几个 GB），再在「开始 − 0.5 到 结束 + 0.5 秒」里求逐字时间，没对上的字在前后锚点之间按字数插值）→
  `fa`（装了新组件才有：每行在窗口里精确对齐，8 行一批；窗口用外面的行开始到下一行开始，或者 `plan` 求出来的）。都有开始时间、又装了新组件时不跑识别。
  比之前统一写法：NFKC、大小写、去标点、繁转简（zhconv）、片假名转平假名。精度单位：中日每个字、韩文每个音节块、拼音文字每个词；标点、空格挂在前一个字后面，拼起来就是原文。
  一行匹配上的不到 60% 只给这一行逐行时间；八成以上的行有逐字时间才算逐字（`Lyrics::recompute_timing`）。识别出来的字只当锚点，写进 TTML 的是歌词原文。
  整首只算逐行时，对上的那几行在 TTML 里照样写逐字的 `<span>`（`ttml::write` 按行看 `real_syls`，有一行有就写 `itunes:timing="Word"`），对不上的行写整行时间（12-07 定的：多存下的是真对出来的，精度照实标）。
  精确对齐常把行首词放在窗口开头：贴着开头时用第二个词的开始减平均词长（S3：英文 239 → 208 毫秒）。日文不用 nagisa 分词，按字交给模型（M3 实测不比分词差）。
- **装、删**（`align::install`、`remove`；命令 `music_pack_install` / `music_pack_remove { key: "align" }`，只在 macOS 编，任务种类 `music_pack`、进度带 `pack`；`deps_status` 多一项 `musicAlign` 带 `bytes`）：
  建环境、pip、下模型、试运行，进度照语音识别那一套（`whisper_setup` 里建环境、跑 pip 的两段抽成了 `make_venv`、`ensure_pip`、`pip_install` 两边共用）。
  包都 `--only-binary :all:`、`--no-cache-dir`；demucs、qwen-asr 用 `--no-deps`，依赖只装推理要的（torch、transformers==4.57.6、huggingface-hub<1.0、einops、julius、pyyaml、safetensors、tqdm），
  不装 gradio、flask、pandas、librosa、nagisa、torchaudio 这些（脚本里给 qwen-asr import 时要的 nagisa、librosa、soundfile 放空模块）。3.11、3.12、3.13 都有现成的 wheel。
  模型放 `<数据目录>/models`（Hugging Face 缓存格式，不用 xet 后端），HF_HOME、TORCH_HOME 指进 `venv-align` 里，`~/.cache` 不留东西。装完写 `venv-align/captae-pack.json`（占多少字节）才算装好；
  删就删环境、两个模型和它们的锁文件，不动语音识别的。实测大小（macOS arm64、Python 3.12）：pip 下载 173 MB（S3 照 qwen-asr 写的依赖全装是 324 MB）、环境占 0.91 GB（S3 1.48 GB）、
  两个模型 1.92 GB；要下载约 2.1 GB，装好一共占 2.83 GB（`deps_status` 的 `bytes` 照记号里实测的写）。
  建环境之前先看会拿哪个系统 Python（`whisper_setup::system_python`，先挑 3.12、3.13、3.11、3.10），不是这几个版本就当场报「请装 Python 3.12」，一个字节都不下
  （合并以后虚拟机里实测：只有 macOS 自带的 3.9 时，原来要下 107 MB、装完 torch 那一批才在 demucs 上报错）。
  下到一半可以停（设置里那一行「取消」，弹窗里那一行「停止」，页脚已经有「取消」）：`pack_install` 看到 `CANCELLED` 就把环境和模型删干净，不悄悄占着磁盘；下载失败的照旧留着，下次接着装。
  装、取消以后的清理、删，同一时间只做一样（`ops/music.rs` 的 `PACK` 锁）：取消以后任务先变成「已取消」、然后才去删，这一两秒里界面上「下载」已经回来了，
  这时再点，新的安装要等清理做完，不和它同时动同一个环境。
  M3 以前装的语音识别没有 zhconv：装新组件、语音识别再下一个模型时补装，对中文歌之前也补（`ensure_zhconv`，12-07 定的：0.2 MB、是已经装了的组件的一部分；不补的话识别出的繁体字对不上简体歌词），装不上照样往下对。
- **实测**（M3，这台 M5 Max；10 首测试歌，中 4、英 4、日 2，和 AMLL 人校的逐字时间比每个字 / 词的开始，口径同 S3）：
  只用语音识别（small，MPS）：中位 120 毫秒，79% 的字有逐字时间，22% 的行只给逐行；同样这 10 首每首都和 S3 的数一样（差几毫秒），10 首里 5 首够「逐字」，另外 5 首整份写逐行；
  一首 4 分钟的歌约 11 秒，内存峰值 0.8 GB。装了「更准的对时间」：每行都有逐字时间，只有文字时中文 85、日文 93、英文 184 毫秒（S3：110、124、265），
  知道每行开始时中文 65、日文 81、英文 159 毫秒（S3：102、123、241），10 首都是「逐字」；一首 4 分钟的歌只有文字时约 35 秒、知道每行开始约 17 秒，
  每一步一个进程、内存峰值 1.6–3.1 GB，另外 MPS 占约 3 GB。中间剪过的 MV（晴天、Shivers）只对不确定的 4 行、9 行，其余照 AMLL；
  没有 Shazam 时核对（李白、后来的我们、晴天、Shivers 的 MV，AMLL 的歌词）：剪辑点都找对了，平移后中位误差只用识别 17（中文）/ 70（英文）毫秒，用精确对齐量偏移 76 / 120 毫秒
  （这 4 首识别碰巧准；10 首里每首整体偏差的中位数识别 131、精确对齐 68 毫秒，所以装了就用精确对齐量）。
  CPU 退路（三步都用 CPU）：4 分钟的歌约 2 分 45 秒，精确对齐 float32 内存峰值 6.1 GB。MPS 在这台上一次都没出错，没走到退路。
- **测试**：`music::align::tests` 用系统的 python3 直接测脚本里的切字、统一写法、动态规划、行首修正，整条用 `testkit` 喂现成的识别结果（`plan --words`，不跑模型）；
  `music::tests` 的 `add_*` 测整条加入的四种情况。要真模型的 `real_*` 设 `CAPTAE_TEST_ALIGN_MODELS=<装过组件的数据目录>` 才跑，验收时再设 `CAPTAE_TEST_ALIGN_REQUIRE=1`（找不到就失败）；
  端到端 `e2e_*` 设 `CAPTAE_TEST_ALIGN_E2E=<测试数据目录>` 才跑（用 Captae 的安装入口从零装，再拿测试歌曲跑完整的加入，用例和评测脚本在 `work/apple-music/m3/`）。

#### 界面（`pages/library/MusicDialog.tsx`、`music.ts`、`dialogs/SettingsMusic.tsx`，M4，2026-12-07）

只在 Mac 版桌面端，入口的判断 `isMac && !WEB && isMedia(a) && a.exists`（`pages/library/music.ts` 的 `canMusic`）。
- 入口：素材库右键和「更多」菜单（同一份 `menu.ts` 的 `assetMenu`）「剪辑…」后面的「加入 Apple Music…」；详情按钮行「发给 AI」后面的音符（平时 / 正在加转圈 / 加过了带小对勾）。
  「加过了」读素材上的 `music`（核心库 `library.rs` 从 `asset_cache` 的 `music` 带出来的 `MusicMark`：加入时刻、persistent ID），在「音乐」里删掉了这里还在，弹窗打开时 `music_prepare` 再问一次「音乐」。
  浏览器插件的「在 Captae 里重试」走 `?asset=<id>&then=music`，素材库选中以后直接打开弹窗。
- 弹窗 `pages/library/MusicDialog.tsx`（affectUI Dialog，蓝本是「用 AI 整理」的多步弹窗）：认歌中（`music_prepare`）→ 确认（改歌名歌手专辑年份、更多信息、换封面、形式、剪掉前后、歌词怎么放、控制权限）→
  加入中（`task_music_add`，步骤线照后端的 `step`，第一次加入时最后一步右边写「等你在系统窗口里点『好』」，看任务的 `wait`）→ 加好了（「在『音乐』中显示」= `music_reveal`，按素材编号）；
  已经加过的第一步换成「这首已经加进『音乐』了」+「改了再加」（不给「再加一份」：S2 实测内容一样的文件「音乐」认得出，再加只回原来那首）；认歌那一步就出错（比如没有 `MusicHost`）也停在弹窗里说核心库给的原因，「再试一次」重新准备。
  弹窗开着时结果画在弹窗里，点了「在后台继续」关掉以后用提示条说（`act.ts` 的 `addToMusic`）。
  一首还在后台加时别的素材照样能加（`busy` 记的是正在加的素材编号，只挡同一条）。「加入中」那一步记着看的是哪个任务，结束后自己去读结果；
  读不到（在别处被取消了、重连对账时去掉了）就重新准备一遍，加没加过由 `music_prepare` 说，不停在「加入中」。
- 歌词默认怎么放：有逐字、逐行时间的直接用；只有文字或时间对不上的，语音识别装着就在本机对、没装只放文字（不默认挡住「加入」）；改了文字以后时间作废，同样按能不能在本机对换成对或只放文字，
  改回原样时换回改之前选的那一种（不是一律回默认：逐行歌词改之前选了「在本机对到每个字」的不该丢）。
  选了「在本机对」而语音识别没装时「加入」是灰的，旁边就地安装；装了语音识别、没装「更准的对时间」时只出一行小字 +「下载」（`music_pack_install { key: "align" }`，M3），不挡着「加入」。
  「更准的对时间」那一行看 `deps_status` 里有没有 `musicAlign` 这个键：后端还不认这个组件时界面上不出。
- 剪掉前后：`music_prepare` 回了 `trim` 才有，挂在「形式」下面，默认开、能关（`MusicAddOpts.trim`）；选了「音乐视频」收起来。
- 设置（`dialogs/SettingsMusic.tsx`，「字幕」后面）：「Apple Music」一组（加入时默认 `musicForm`、用 Shazam 认歌 `musicShazam`、控制「音乐」的权限 +「打开系统设置」），
  「在本机对歌词时间」一组（语音识别只写状态、点了滚到「字幕」那一组；更准的对时间：下载 / 删除，进度在原地）。弹窗里改了形式也改设置里的默认。窗口回到前面时两处都再问一次权限。
- 命令是上面「系统接口」一段的 `music_cmds.rs`。界面不自己猜原因：出错时弹窗那一步、提示条都把后端给的整句显示出来（「没加进『音乐』：…」带着原因，长路径也折行）。
  「音乐」没开着时 `music_permission` 一律回「还没问过」（查不了），所以那一行说的是「可能会问」「加入时会再查一次」，不说一定会弹窗；
  只换封面再加，「音乐」会当成同一首、封面不换，「改了再加」那行小字照实写。第一次加入时任务停在最后一步、带 `wait: "perm"`，步骤线那一步右边写「等你在系统窗口里点『好』」，这时「停止」是灰的。
- 开发版（debug 编译）设了 `CAPTAE_TEST_MUSIC_HOST=<目录>` 时登记一个假的「音乐」（`music_test_host.rs`，登记在 M2 的真实现后面、后登记的算数：认歌默认认不出，`CAPTAE_TEST_MUSIC_SHAZAM=<json>` 按段给结果；加入是复制进那个目录；`CAPTAE_TEST_MUSIC_PERM` / `CAPTAE_TEST_MUSIC_FAIL` 换权限和出错），
  在没有 Apple 开发者签名、不能碰「音乐」资料库的机器上也能把界面从头点到尾；正式版里没有这段代码。
- 演示后端 `dev/mock-music.ts`（带 `&music`），各种情况的网址参数写在文件头；动效见 `docs/MOTION.md` 配方 r。

## 7. AI 助手（MCP）

预设的 AI 权限（预设上的「AI 助手也能用」）查在 `Core::add` 里：`download` 带 `preset`、`preset_run` 带 `url`，以后别的工具，只要是 AI 助手交来的任务都过这一道；
`preset_run` 对素材库里的素材跑预设时自己查。不存在的和没许用的回同一句话（`PRESET_NOT_FOUND`），试不出用户有哪些预设（原来只有 `preset_run` 查，`download` 能绕过去，安全扫描 F7、F9）。

工具：`download`、`convert`、`subtitle`、`trim`、`concat`、`library_query`、`search_cues`、`get_cues`（6.0）、`search_frames`（6.3）、`library_categories`、`library_set_category`、`library_add_tag`、`preset_run`、`preset_list`、`share_video`。
AI 助手不用 Captae 里填的模型：它自己就是模型，可以用 `library_categories`、`library_set_category` 替用户整理（放进去的算用户亲手放的，见 6.1）。
AI 访问关掉时 `tools/list` 返回空列表，单独关掉的工具不出现；设置变化时发 `notifications/tools/list_changed`。每个 MCP 进程把客户端名称和心跳写进 `<数据目录>/mcp_clients/`，
AI 助手页据此显示「已连接 · Claude Desktop · 2 分钟前用过」。工具名只用小写字母和下划线，界面上显示成 `captae.library.query` 这种样子。

- **提示词模板和资源**（`mcp_prompts.rs`，2026-11-30，参考 sdown 的「拉片角色」）：sdown 是自己去调本机的 claude / codex 跑拉片（花用户的订阅额度、权限放得很开）；这里反过来，
  Captae 只给模板，用户自己的 AI 来跑，Captae 不花额度。`prompts/list` 4 个：`analyze_shots`（镜头和画面）、`structure`（结构）、`key_points`（要点和金句）、`find_clips`（能剪出来的片段，多一个 `goal`）；
  参数 `asset_id` 或 `url`，正文让 AI 先调 `share_video`、`get_cues`，只问看图、读字幕答得出来的（不问配乐、剪辑节奏这类它只能编的），时间要对齐字幕句子，用户的语言回答。只写英文。
  资源：`captae://share/<目录>/context.md`、`transcript.srt`（数据目录 `shares/` 下最近 20 次「发给 AI」的材料）。目录名在地址里按百分号编码（有空格、中文、`#`），
  读的时候解码以后要和 `shares` 下真有的一个目录完全一样（不拼路径猜：Windows 上「C:」只算一段），文件只认这两个、而且是普通文件（符号链接、管道不读），超过 4 MB 不读；找不到回 -32002。
  模板 `captae://asset/{asset_id}/cues`，读的时候走 `get_cues` 工具（单独关掉了就读不了，调用记录里有）。AI 访问关掉时都是空的；关掉 `share_video` 时没有模板和材料，关掉 `get_cues` 时没有逐句字幕的模板、
  模板正文也不让 AI 调它（用 share_video 文字稿里的时间），关掉 `trim` 时「能剪出来的片段」只问用户要哪几段。
  `initialize` 的 capabilities 多了 `prompts`、`resources`（listChanged）：工具开关变了发 tools 的 list_changed 时，prompts、resources 的也一起发。
- `download` 失败返回 `{"error": "DOWNLOAD_FAILED", "message", "code", "raw", "action", "next", "startsAt"?}`，AI 能据此告诉用户下一步。遇到列表、没给 `items` 时返回 `status: "choose"` 和 `entries`，
  AI 用同一个链接加 `items` 再调一次；`record_live: true` 从现在开始录直播；`start` / `end` / `precise` 只下一段（4.9）；`skip_sponsors` 去掉赞助片段（4.13）。
- 基础模式下 AI 只能用这些参数，Captae 自己决定编码细节；高级模式打开后才接受 `ytdlp_args`、`aria2_args`、`ffmpeg_args`、`overwrite`。用户可以整体关掉 AI 访问，也可以单独关某个工具。
  每次调用（包括被拒绝的）都记录，按「改了东西 / 只读 / 没让做」（`agent_calls.kind`）分开留：后面查得再多，前面做过的事还在（2026-12，安全扫描 F23；原来只留最近的，连着查几百次就能把前面的挤掉）。
  AI 助手看不到任何 cookie；它发起的下载交给桌面端时，和其他任务一样按第 5 节的规则用登录状态。

## 8. 浏览器插件（`extension/`）

- 后台（`background.js`）只旁听网络请求的响应头（不拦截、不改写），按扩展名和 Content-Type 认出视频、声音、大于 120 KB 的图片和 M3U8，M3U8 会读列表拿清晰度。
  后台自己发的请求守这几条（2026-12-03，安全扫描 F10、F12；规则在 `lib/sniff.js`，`scripts/test-extension.mjs` 测）：
  - 登录状态带给谁：再读嗅探到的列表时，发起那次请求的页面（`webRequest` 的 `initiator`）和它同一个网站才带 cookie（`listCreds`）；列表里写的清晰度地址和列表同一个网站才带，
    不是 http(s) 的、列表在外网却指到内网和本机的不读（`variantCreds`）。「同一个网站」从严：一样，或者一个是另一个的子域名。
    原来一律 `credentials: 'include'`：插件有所有网站的权限，恶意网页、广告框架能借它带着用户的登录状态去请求任何网站。
  - 不跟跳转（`redirect: 'error'`，嗅探到的已经是跳转完的地址；还在 3xx 的列表地址不收），正文最多读 4 MB（`fetchList`）。读不到就不显示清晰度和大小，桌面端下载时自己再读。
  - 代网页去读的地址（看大小的 HEAD、做帖子图片和存网页时取图片和样式表）：网页在外网、地址却写明是内网或本机的，不读（`pageMayFetch`）。
  - M3U8 的属性行从左到右走一遍（原来的正则在一长串没有 `=` 的字符上来回试，8 万个字要几秒、几 MB 能把后台卡死），超过 8 KB 的行不看。
  - 交给 Captae 的 `Referer`（防盗链要看它）照浏览器的做法给（`refererFor`）：同一个源给网页的完整地址、去掉 `#` 后面那段，别的源只给「协议://主机/」，https 网页读 http 地址不给。
    原来一律给标签页的完整地址。
  YouTube、B 站、抖音这类网站不列零碎的分段请求，整页交给 yt-dlp。每个标签页的发现存在 `storage.session`，工具栏图标上显示数量。网页本身打不开（证书错误、被拦截、4xx/5xx）时不算能下载。
  网站私有加密、下下来是花的 HLS 不列（`lib/sniff.js` 的 `scrambledHls`，GitHub issue #20，2026-12-17）：央视网的高清（`/asp/h5e/`、`/asp/enc/`、`/asp/enc2/`），
  列表里没有 `EXT-X-KEY`、分片的画面数据是打乱的，解开等于绕开网站的保护（第 5 节），不做。嗅探到时只在标签页上记一笔（`scrambled`），
  网页上的菜单按网页交给 Captae（读网页链接拿到的是不加密的那一路，这条节目只有 270p）、说明一句。
- 网页部件（`content.js`、`lib/kit.js`、`lib/ui.css`，第二版设计）：鼠标停在视频上出现按钮组，清晰度菜单（分辨率、格式、大小、「推荐」、下载过了），右下角进度卡片（可以收起成小胶囊）、
  右键菜单。全部在封闭的 Shadow DOM 里、纯 CSS 动效，网页样式影响不到它。注入网页的字体叫 `Captae Geist`，不和网站自己的 Geist 混在一起。
  部件的外壳 `<captae-ui>` 挂在 `<html>` 底下。有的网站（X 的新版网页，2026-12-22 没登录时的帖子页、主页都是）由 React 从 `<html>` 起接管整份网页，接管时把不认识的节点一起删掉：帖子里的下载按钮还在，点了没反应，因为菜单、卡片画在外壳里。
  所以 `content.js` 的 `stay` 盯着 `<html>` 的直接子节点，外壳、字体样式被拿掉就放回去；10 秒里最多放回 20 次（`lib/guard.js` 的 `putBackLimit`），网站盯着删就先停手，不来回抢；要开菜单、出卡片时（`put`）再放一次。
  网页变了就重新找 `<video>`：有变动时最多每 300ms 扫一次，视频开始播、读到尺寸时（捕获阶段的 `play`、`loadedmetadata`）马上扫。
  原来是「网页安静 400ms 才扫」，小红书、抖音的播放器每 250ms 左右改一次时间文字，弹窗里的视频一直没有按钮组。菜单开着时 Esc 只关菜单（window 捕获阶段拦下按下和紧跟着的松开，小红书松开 Esc 时关弹窗）。
  站点模块可以说哪些视频上不放按钮组（`noOverlay`）：B 站卡片上的悬停预览（首页、搜索页、推荐的卡片，GitHub issue #25，2026-12-17）——按钮组贴在预览右上角，
  正好盖住 B 站自己的「稍后观看」；要下点进视频页用操作栏里的按钮，或者在卡片上右键。
- 视频属于哪条帖子（站点模块 `lib/sites/<网站>.js`，2026-11-28 加，YouTube、X、小红书、B 站）：有模块的网站，网页上的视频一律按模块认出来的帖子交给 Captae，不用标签页的网址
  （信息流里标签页的网址是首页、搜索页；帖子页上回复里的视频也不是主帖的）。模块给出帖子地址和编号：X 取视频所在的 `<article>` 帖子头上的 `/用户名/status/编号`（引用帖外面那层盖满整块的链接不算），
  编号取封面地址里的媒体编号（GIF 取封面文件名）；YouTube 看视频页取网址的 `v=` 并和 `ytd-watch-flexy` 的 `video-id` 一致，Shorts 取这一格（`ytd-reel-video-renderer`，YouTube 同时在用的另一种版式叫 `ytd-reel-video-renderer-cow`）里的 `/shorts/编号`，首页悬停预览取预览里的链接；
  小红书取弹窗遮罩的 `note-id`（和网址一致），地址带上 `xsec_token`；B 站视频页取网址的 BV 号和 `p=`，卡片上的悬停预览取卡片的链接；老的 av 号地址（`/video/av170001`）下载引擎读回来的是 BV 号，按 B 站公开的换算（`bili.js` 的 `av2bv`）算出 BV 号再比，原来永远「没对上」。
  交出去之前比一次：菜单打开时读清晰度（`probe`）回来的 `id`（核心库 `ProbeInfo.id`，yt-dlp 的 `id`）、封面地址和网页上的编号比（`content.js` 的 `verify`）。
  对不上就不下，菜单里说明、给「在新标签页打开这条帖子」；认不出是哪条帖子也不下（不退回标签页的网址）；读回来没有编号（老版本 Captae）照旧交出去。
  多视频的帖子读回来是列表，对上的那一条带 `playlist_item` 只下它，另给「在 Captae 里选要下的」。「发给 AI」也先比，对不上不发。
  **哪些网站真的在比编号、哪些靠认帖子**（2026-11-28 发版前审查第 2 项）：交出去的地址和比对用的是同一个编号时，`verify` 只能拦下读不出、读错的，拦不住认错了帖子，所以分两种：
  - 比对编号：X（编号取视频封面里的媒体编号，和帖子地址分开来源，帖子认错了比得出来）。
  - 靠认帖子，编号取自视频元素自己身上（认帖子这一步本身不会因为网址、滑动认错）：TikTok（播放器外层 `xgwrapper-…-<编号>`）、抖音（这一格的 `data-e2e-vid`）、
    Facebook Reels（视频外层的 `data-video-id`）、Facebook 信息流里那一排 Reels、Instagram 原声页和个人主页的格子（包着视频的 `/reel/<编号>` 链接）。
  - 靠认帖子，编号取自网址或帖子里的链接：YouTube（网址 `v=` 和 `ytd-watch-flexy` 的 `video-id` 一致才认）、B 站（网址或卡片链接，av 号换算成 BV 号）、
    小红书（弹窗遮罩 `note-id` 和网址一致才认）、Instagram 信息流（帖子里指向帖子的链接都是同一个编号才认，有两个不同的就认不出）、
    Facebook 信息流（只认视频前面、帖子本身的链接，评论里、帖子后面的不算，几个一样才认；时间链接还是 `#` 时认不出）、
    Instagram、Facebook 的 Reels 页按网址认时（见下面第二批）：只认窗口正中、网址稳定了 0.7 秒、在播的那一个，交出去之前除了编号还比时长（站点模块 `match` 的第三个参数，
    网页上这个视频的 `duration` 和读回来的差超过 1.5 秒和 3% 就算没对上：网址还停在上一格、正中放的是广告时编号对得上、时长对不上）。
  认不准一律当认不出（不下、说明），宁可不给也不下错。Aside 里登录过的真网页上快速往下滑对照过（work/fix-native-buttons/test/aside_owner.py）：Instagram Reels 改之前 91 次读取认错 1 次、改之后 0 次；
  Facebook 信息流那一排 Reels 改之前认错 1 个（取了帖子里第一个链接）、改之后 0 个；Instagram 原声页改之前认成「audio」、改之后认不出。
  多视频帖子的「发给 AI」：网页上认出是哪一个（`verify` 对上的条目）就带 `playlist_item` 交出去，只发那一个；认不出是哪一个不发、说明；
  操作栏的按钮管整条帖子，菜单里不给「发给 AI」（每个视频上的浮动按钮组有，只发那一个）。认出了帖子就先读一次清晰度再交出去（读过的不再读）：
  网页上读不出编号时也要知道是不是多视频，不读就交出去的话，Captae 的素材库里已经有这条帖子的某一个视频时会直接拿它去发。
  调试开关：插件后台 `chrome.storage.local` 设 `cxDebug: true`（网页部件读不了 `storage.local`，由后台在 `get-settings` 的回话里转给它，`debug`），认出来的帖子和比对结果写在 `<video>` 的 `data-captae-post`、`-key`、`-n`、`-check`、`-covered` 上，
  原生按钮的状态写在 `<captae-nb>` 的 `data-captae-state`、`-say`、`-images` 上（测试脚本读），正式用的时候不写。
- 放进网站操作栏的下载按钮（站点模块的 `slots` 和 `CSS`，2026-11-28 加）：YouTube 看视频页点赞左边「[Captae 的标] 下载 ⌄」（YouTube Premium 自己也有「下载」，带标才分得出来）；
  Shorts 右边那一列分享下面，菜单往左开；X 带视频或 GIF 的帖子操作栏里书签和分享之间（操作栏取这条帖子自己的、不在视频播放器里的最后一个 `[role=group]`：
  鼠标停到视频上时播放器控制条也是 `[role=group]`，排在操作栏前面；分享前面还有「做成图片」，见下面「X 帖子做成图片」）；小红书笔记弹窗和笔记页互动栏评论和分享之间；B 站视频页「转发」后面。
  B 站视频页是 Vue 2 服务端渲染的，等主程序接管（`#app` 上的 `data-server-rendered` 去掉）以后才放（GitHub issue #27，2026-12-17）：原来播放器一出来就放，
  接管时 Vue 发现操作栏里多了一个元素，扔掉整个 `#app` 重画，挂在旧 DOM 上的页头跟着没了。观察器也盯这个属性，去掉以后马上补上。外壳不借 B 站的类名。
  按钮是网站 DOM 里的 `<captae-nb>`（封闭的 Shadow DOM），尺寸、颜色、悬停照旁边的按钮（颜色每次扫描时从旁边的按钮读，跟着浅色、深色变）；点开是同一个清晰度菜单，最下面多一项「发给 AI」
  （有原生按钮的视频不再出浮动按钮组，那里原来有「发给 AI」）。一条帖子几个视频时，操作栏按钮的菜单交给 Captae 选，每个视频上的浮动按钮组只下那一个。
  按钮上显示状态：下载过了（图标换成带勾的，YouTube、B 站、Shorts 的字换成「下载过了」），正在下（进度环，按帖子地址记，信息流里几条同时下各显示各的）。
  进度环的底圈和「还不知道进度」时呼吸的点跟着按钮的字色（`NB_BASE` 里 `--ink-3: currentColor`、`.cx-ring .bg`），深色网页、盖在视频上的那一列（白字）上也看得见；
  原来 `<captae-nb>` 里没有 `--ink-3`，点退回成黑色、底圈是 12% 的黑，深色底上看不见。浮动按钮组、卡片的进度环（`ui.css`）不变。
  网站重绘、换内容后每次扫描都重新放回去；找不到操作栏时不加，浮动按钮组照旧。在网站的点击、快捷键上拦下按钮自己的事件（X 点帖子任何地方都会打开帖子页）。
- 第二批（2026-11-28 加）：TikTok、抖音、Instagram、Facebook（站点模块 `tiktok.js`、`douyin.js`、`instagram.js`、`facebook.js`）和 X 图片帖。
  对应：TikTok 推荐流的网址一直是 /foryou，视频编号取播放器外层 `xgwrapper-<序号>-<编号>`，这一格里没有作者，交出去写 `tiktok.com/@/video/<编号>`（yt-dlp 认）；
  推荐流右边那一列不在格子里（2026-11-28 实测）、跟着正中那一格换：按钮对应正中那一格要这一格已经在正中待了 0.7 秒、视频在播，不然这一次标 `unsure`，菜单里说「视频还在切换，等它开始播放再点下载」；
  单个视频页播放器外层没有编号时才按网址认（同样要稳定、在播，再比时长）；
  抖音每一格有 `data-e2e-vid`（弹窗时和网址 `modal_id` 一致），交出去写 `douyin.com/video/<编号>`（下载引擎要浏览器的 cookies，插件照常带）；
  Instagram：包着视频的 `/reel/<短编号>` 链接（原声页、个人主页的格子）优先；帖子（article）里的 `/p/`、`/reel/` 链接，都是同一个编号才认；
  Reels 页每一格没有链接，网址跟着正在播的那一格换：只认窗口正中（没有别的在播的视频也跨在中线上）、网址稳定了 0.7 秒、在播（或者网址换了以后最后开始播的就是它）的那一个，再比时长。
  编号后面不能再跟一段路径：`/reels/audio/<编号>/` 是原声页，原来认成编号「audio」。
  Facebook：视频外层的 `data-video-id`、包着视频的 `/reel/`、`/videos/`、`watch?v=` 链接优先；信息流帖子只认视频前面、帖子本身的这几种链接（评论里的、帖子后面的不算），几个一样才认；
  Reels、视频页按网址认时和 Instagram 的 Reels 一样（正中、稳定、在播、比时长）。
  多张的 Instagram 帖子读回来是列表，列表本身的编号（`ProbeInfo.id`，`Probed::List.id`）是帖子的短编号，条目对不上、列表对上也算这条帖子。
  按钮：TikTok、抖音、Instagram Reels、Facebook Reels 放在视频旁边那一列分享下面（`col`），Instagram 帖子下面那一排分享后面（`row`），
  横的还是竖的看分享那一项有没有同一行的兄弟。两种样子都照分享那一项量：图标大小、字的字体字号颜色、阴影（只抄 `drop-shadow`，Facebook 用 filter 给图标上色，抄过来会变灰）、
  图标外面那一圈底（Facebook 的深灰圆）、外边距和高度；旁边那一项没有字（Instagram 帖子下面）就只放图标。竖的一列不抄宽度：那一列按最宽的一项撑开，抄了会越撑越宽（抖音实测 8 秒撑到 5000 多像素）。
  抖音鼠标离开那一列会把整列藏起来：按钮一时看不见时菜单留在原地，不跳到窗口左上角。Facebook 信息流里的视频帖子先用浮动按钮组（只认对了帖子）。
  X 图片帖：和视频帖同一个位置，菜单「全部 N 张原图」和每一张（信息流里看不出正在看哪一张），原图 `pbs.twimg.com/media/<编号>?format=…&name=orig`；
  图片在 `/photo/<n>` 的链接里，没登录时帖子页上不在链接里，按网页上的顺序取这条帖子自己的图（引用帖里的不算）。图片帖的菜单、下载各网站共用（站点模块给 `images`、`note`、`imageMeta`）。
  外部贡献 PR #10（作者 iF2007，2026-12-17 搬进 1.0）：原来一个 `/photo/` 链接都没有时直接回空、上面那段走不到；帖子页的主帖没有自己的帖子链接时
  `note`、`imageMeta` 不像 `owner` 那样用网址兜底（现在三个共用 `postAt`）；图片载完也扫一次（只在 X、小红书）；插件重新加载后旧脚本放进操作栏的按钮跟着拿掉（旧脚本每次扫网页之前先看 `chrome.runtime.id` 还在不在，不在就收起；原来要等它下一次和后台说话失败才收，不点它就一直留着，2026-12-18 Devin 实测）。
  Instagram 图片帖（2026-12-28 加）：和视频帖同一个位置，菜单和小红书一样是「全部 N 张原图」「只下这一张」。信息流里是 `article`；帖子页和个人主页的弹窗没有 `article`，
  从分享那一排往上找第一层装着大图的容器，只认 Instagram 图片服务器（`cdninstagram.com`、`fbcdn.net`）上 240 像素以上、不在链接里的图（评论里的动图在 `cdn.fbsbx.com`，有 307 像素宽，按大小分不开）。
  多图帖的轮播是 `ul`，网页只挂正在看的和相邻的一两张，每张按自己的 `translateX` 算序号，第一个 `li` 是撑总宽度用的。其余几张打开菜单时向 Instagram 自己的接口要
  （`/api/v1/media/<编号>/info/`，编号由帖子短编号换算，同源、带浏览器里的登录，只读），取每张最大的一档；接口回的文件名和网页上显示的对得上才用。
  没登录、超时（8 秒）或对不上时只给网页上已经有的几张，菜单里写明尺寸可能小一些、也可能不全。图片和视频混着的帖子：正看着视频时按钮管视频，正看着图片时菜单只列图片，文件名里的序号是它在帖子里的第几张。
- Threads（2026-12-29 加，站点模块 `threads.js`，没登录时在帖子页、个人主页上实测）：操作栏里分享后面，样子照 X 那种只有图标的（`x`），颜色照旁边的图标，鼠标停上去一层淡底。
  每条帖子是一个 `[data-pressable-container]`（没有 `article`），引用的帖子在里面再套一个、有自己的操作栏，各管各的；短编号从包着 `<time>` 的链接里取，点开大图的查看器里没有这个链接，看网址。
  操作栏按样子认（一排 3 个以上带图标的 `[role=button]`、高度不超过 60 像素、取最后一个）：图标的名字跟着界面语言变，多张的帖子里每个视频上的静音按钮也会排成一排。
  图片在 `<picture>` 里，全部图片都已经在网页上，`srcset` 最大的一档就是上传时的尺寸，不用问接口；看不出正在看哪一张，菜单里每张列一行（和 X 一样）。
  视频的封面图不在 `<picture>` 里，和下载引擎读回的列表比封面的文件名，知道是第几个。图片和视频混着的帖子，操作栏的按钮交给 Captae 选；每个视频上的浮动按钮组只在视频够宽（240 像素）时出，多张的帖子里常常不到这么宽。
- 小红书图文笔记（2026-11-28 加）：同一个位置的按钮，菜单是「全部 N 张原图」「只下这一张」（只有一张时是「原图」）。图片从弹窗轮播里读
  （`data-swiper-slide-index`，首尾复制出来的 `swiper-slide-duplicate` 不算），原图是 `sns-img-qc.xhscdn.com/<fileId>`（fileId 从显示的地址里取，`rednotecdn.com` 上的也一样），
  按文件头认格式（服务器常回 `application/octet-stream`）；原图是 HEIC 时换成加 `?imageView2/2/format/jpg/q/95` 的同尺寸 JPEG，都取不到用显示的那一档 webp。
  后台取图（`fetch-data`，不带 cookie 和来源），几张打成不压缩的 zip（`01.jpg`…），存到浏览器的下载文件夹（`<a download>`，不用 `downloads` 权限）。不交给下载引擎（引擎不下图片帖）。
- 菜单里的「全部清晰度和格式（N 种）」（2026-12-30 加，只有整页交给下载引擎的视频有）：上面几档还是最多 4 个，都存成 MP4；这一行点开在同一个菜单里换成完整列表（`content.js` 的 `streamOptions`、`renderAll`，和「更多字幕」同一套），
  一行一路：清晰度、格式和编码、码率、大小。点了交 `stream`、`quality`、`format`（`background.js` 的 `request`）。在这里选的不记成下次的默认清晰度。1.1.0 及以前的 Captae 不回 `streams`，这一行不出来；
  1.1.0 及以前的服务器不认 `stream`、整个拒掉（400），插件去掉它再交一次（`lib/server.js` 的 `add`）。工具栏面板没有这一行，照旧最多 4 档。
- 菜单里的「字幕」（2026-11-28 加）：读清晰度时 Captae 顺便带回字幕列表（`ProbeInfo.subs`，`subtitle::tracks_from_info`：人工字幕全列，自动字幕只列原始语言；
  YouTube 机翻的语言常被 429 拦，不列）和视频语言（`ProbeInfo.lang`）。没有字幕的视频不出这一节。先放 3 条，一种语言一条（界面语言、视频原语言、英语的顺序，
  中文按界面的简繁挑），其余收进「更多字幕（N 种）」，点开在同一个菜单里换成完整列表，最上面「返回」；列表比窗口高时菜单放在按钮下面（或上面）空间大的一边、限高滚动，不盖住按钮。
  名字按界面语言写（浏览器的 `Intl.DisplayNames`，认不出的用 yt-dlp 给的名字）。设置里填了「AI 模型」（`/v1/probe` 回 `canTranslate`）、界面语言又没有人工字幕时，多一条「翻译成（界面语言）」：先下视频原语言的字幕再翻
  （要翻的那一条本来就是界面语言时不给）。语言代码先去掉 `-orig` 和 B 站 AI 字幕的 `ai-`（`lib/subs.js`）：B 站的 AI 字幕 yt-dlp 给的代码是 `ai-zh`、`ai-en`，
  原来语言取成「ai」，显示成「ai（ZH）」、排序和「翻译成」都错；现在显示「中文 · 自动生成」，和 YouTube 的自动字幕一样（核心库 `tracks_from_info` 把它算作自动生成）。
  点了交给 Captae 一个后台任务（宿主 `subs` → 本机接口 `/v1/subs` → `subtitle::from_url`，种类 `subs`，不叫 `subtitle`：素材库按 `subtitle` 认自己「生成字幕」的进度），
  只下这一条、转成 SRT：视频已经在素材库里时放在视频文件旁边、文字写进那条素材（全文检索搜得到），不在时放到保存位置，文件名「标题.语言.srt」。带这个网站的登录状态（B 站的 CC、AI 字幕要登录），YouTube 先不带、要登录才带。
  右下角卡片跟着任务（和「发给 AI」一样轮询 `task`），好了给「复制文字」和「在访达中显示」。任务自己说现在在做什么（`TaskStatus.note`：正在下载字幕… / 正在翻译字幕… / 正在保存字幕…，
  按界面语言写好，说法换了马上报、不和进度一起限频），卡片和桌面端下载页那一行照着显示；原来按进度猜（翻译时下好原文是 30%），不翻译的任务存文件时进度到 95%，闪一下「正在翻译字幕…」。「在访达中显示」经本机接口 `/v1/focus` 带任务编号，
  只认 `subs` 任务写出来、还在的文件（插件不能传任意路径，别的编号回 404），桌面端只在文件管理器里选中、不把 Captae 拿到前面。
  桌面端下载页把 `subs` 任务列在各页签最上面（`pages/downloads/SubsRow.tsx`：正在下 / 已完成 · 文件名 · 在访达中显示 / 没下成的原因；不能选中，没有详情；只记这次打开期间的）。
- 网页里复制了视频链接：网页上什么都不弹（原来右下角会弹卡片问要不要下载，打扰人），后台判断是视频链接后经宿主（`copied`）记下什么链接、什么时候，
  1 分钟内打开 Captae 时由 Captae 来问（见 9.1）。
  只认用户自己做的复制（`lib/guard.js`，2026-12-03，安全扫描 F2）：`copy` 事件要是浏览器发的（`isTrusted`），`page-hook.js` 用 `postMessage` 转来的那一种要这个网页刚被用户点过、按过
  （`navigator.userActivation.isActive`；真的 `writeText`、`execCommand('copy')` 本来就要它）。网页里的脚本照着格式自己发一条不算。
  剩下的口子：用户刚在这个网页上点了别的东西的那几秒里，网页能塞进一条；塞进来的也只是一笔记录，系统剪贴板里不是这条链接就不会问，问之前 Captae 不读它，宿主也不记内网的地址。
- 在浏览器里登录的过渡页（插件页 `popup/login.html#<令牌>`，源码 `apps/desktop/src/extension-popup/login/`，和工具栏面板一起构建）：见 5.2。
- 工具栏面板（源码 `apps/desktop/src/extension-popup/`，`npm run build:popup` 构建到 `extension/popup/`）：这一页找到的东西、每一条的进度、「下载过了」、全部下载，
  两个开关（在网页上显示下载按钮：管浮动按钮组和放进网站操作栏的按钮两种；带上这个网站的登录状态）。
  - **一页好几个视频的网站按帖子列**（2026-12-30，站点模块的 `posts()`，现在只有抖音有；合并规则在 `lib/found.js`）：推荐流、精选点开的弹窗的网址不是视频页，没有「整页」那一条，
    原来列的是嗅探到的直链，没有封面、名字是一串编号，里面叫 `stream-<数字>` 的还是推荐流里直播间的预览。现在从网页上每一格（`data-e2e-vid`）读出封面、标题、时长，
    地址写 `douyin.com/video/<编号>`，和「整页」那一条一样交给下载引擎（`src: 'post'`）。正在看的排最前面、写「正在看」，划过去的也留着（同一个路径里最多 40 条）；
    认出了帖子就不再列视频直链，认不出（网站改版）时照旧列。清晰度先给通用几档，不一条条去读：一次读几十条太慢，也容易让抖音要验证。单个视频页的封面、标题补到「整页」那一条上。
  - **小图片**（2026-12-30）：不到 120 KB（从网页元素里找的是不到 800×450）的图原来直接丢掉。现在面板打开时让网页部件找一次长宽都到 48 像素的 `<img>` 和背景图，另外放着（`t.small`，一次最多收 150 张，正在下、下过的另外留着），
    没点「显示」时不算进面板上的数量，角标一直不算，列表下面写「还有 N 张小图片没列出来」，点「显示」才列（记在设置 `small` 里），列出来以后「全部下载」也包括它们。地址看不出是图片的（没有扩展名）不收，会被当成网页。
- 网页上的地址指到这台电脑上、内网里时（本机测试页、路由器管理页上的视频）：Captae 不读（第 3 节），卡片标题「Captae 不读这个地址」（按失败原因 `internal_address` 认，不说「视频不在了」）。
  要下自己 NAS 上的文件，把链接粘进 Captae。
- Captae 没打开或没装时，图标变灰加橙点，面板和卡片说清楚，并提供「打开 Captae」。插件 ID 由 manifest 里的 `key` 固定为 `docjnhebpmdchlahmhkjladmehlcfkcp`，和宿主清单里的一致。
- 录直播：卡片和面板里的「正在录制 · 已录」「停止并保存」「取消录制」见 4.6；和 Captae 之间连不上、一时没回话时怎么说见第 3 节。
- X 帖子做成图片（`lib/xcard.js`，2026-11-24 加）：操作栏里一个只有图标的「做成图片」按钮，右键菜单里也有。
  - 按钮（2026-11-30 从浮动胶囊改过来，站点模块 `x.js` 的 `toolSlots`、`content.js` 的 `scanTools`）：每条帖子都有，不只是带视频、图片的。
    放在网站 DOM 里的 `<captae-ximg>`（封闭的 Shadow DOM，和下载按钮共用 `NB_BASE` 和 `x.js` 的 `CSS`），分享前面；有下载按钮时排在它后面：书签、下载、做成图片、分享。
    两个按钮都按「排在谁前面」放（下载排在 `<captae-ximg>` 前面），网页每变一次不会互相挤。尺寸、颜色、悬停照旁边的按钮；一直在那一排里，没有进场动画。
    「在网页上显示下载按钮」关掉时一起收起。调试开关开着时 `<captae-ximg>` 上写 `data-captae-post`。
  - 嵌着 X 长文的帖子不出（出「存成 Markdown」，见下面）。
  - 引用的帖子没有自己的操作栏，按钮做的是外面这条；要做引用的那条，打开它再点（引用框里可能只有前一段，不从那里做）。
  - 找不到操作栏的帖子照旧在右上角（X 自己的按钮左边）浮出「做成图片」胶囊；操作栏里有按钮的帖子（连同它引用的帖子）不再浮出。
  - 实测脚本 `work/x-image-button/t_ximg.py`（Chrome for Testing 加载开发版插件，没登录 X，两条视频帖和它们下面只有文字的回复，16 项）。
  数据从用户正在看的网页上那条帖子的 DOM 读（`xcard.js` 的 `readCard`，2026-12-29 改）；头像、配图由后台取成 data URL（`fetch-data`，和存成 Markdown 共用）。
  原来取的是 X 给网页嵌入帖子用的公开接口 `cdn.syndication.twimg.com/tweet-result`，2026-12 起没带签名的请求一律回 403（插件一直报「读不到这条帖子」）；签名由 X 混淆过的脚本算，不去破解，接口的代码整个去掉了。
  - 新版、旧版（`data-testid`）两套标记都认，认哪条帖子、正文、「显示更多」、引用的帖子和存成 Markdown 用同一套（`x.js`、`article.js`）。旧版只在照着标记写的模拟页上测过。
    作者名从 `@用户名`（`[dir=ltr]`）往上找；认证的颜色看图标（`#icon-verified-business` 金、`-government` 灰、其他蓝）；头像方的还是圆的看 `.x-avatar` 的圆角；发帖时间从编号算（雪花编号）；
    赞和回复取按钮 `aria-label` 里的完整数字，没有数字或者只有「1.9K」这种缩写时是 0、不画；链接用网页上显示的字（长的带「…」）。
  - 引用的帖子的正文、图片只画在引用框里。引用框里 X 只放长帖的前一段，按长度估出来是断开的，末尾加「…」（和存成 Markdown 一样，可能多标）。
  - 链接卡片：正文外面、里面是整块的 t.co 链接。X 长文（信息流里的卡片，或者右键从打开的长文帖子页做）：画封面和标题，不拿长文开头几段当正文。
  - 右键点的链接指向的帖子不在这一页上（引用的帖子也算）：网页上没有可读的，提示打开那条帖子再试。
  卡片是一段内联样式的 HTML（样式都挂在 `.xc-root` 下，不会套到部件自己的元素上），放进 SVG `<foreignObject>` 按 3 倍画到 canvas，600 宽的卡片出约 2000 像素宽的 PNG。
  右下角卡片里预览、换浅色深色（没选过跟网页，选过以后一直用上次选的）、复制图片、下载。折叠的长帖先替用户点「显示更多」再读，8 秒没展开就报错、不出半截的图（`content.js` 的 `expandPost`，和存成 Markdown 共用）。
  - 是哪条帖子：`content.js` 的 `postId` 用站点模块 `x.js` 的 `note`（`postOf`），跳过引用帖和它外面那层盖满整块的链接；认不出时只有最外层的帖子用网址里的编号。
    帖子页上引用了别的帖子的主帖，第一个帖子链接是引用帖外层那个（2026-12-02 实测），原来取第一个链接，做出来的是被引用的那条（0.5.0 发版前审查中-1）。
  - 配图（外部贡献 PR #9，2026-12-02 合并，issue #8）：最多 20 张。1–4 张照原来的排法；5–20 张拆成两张一行和三张一行的组合，最多 3 列，每行排满不留缺角。
    卡片上「填满 / 原比例」切换（帖子自己或引用的帖子有图时出现），默认填满，记在 `chrome.storage.local` 的 `xorig`：原比例时单张按原图的宽高比整张画，多张时同一行等高、列宽按各图比例分，比例差太多时退回等宽列加 `object-fit: contain`。
    浅色深色选过以后记在 `xtheme`。取图最多 6 路同时，超过 4 张时配图取 `name=medium`（最长边 1200，格子小，够画；20 张都取 large 时一条消息可能有几十 MB）。
    网页上没画出来的图读不到。宽高用网页上写的，没写的（视频封面、旧版网页）量取回来的图。画布太高时 `rasterize()` 降低倍数，不超过 16000 像素高。
  - 译文（2026-11-30 加）：登录 X 以后 X 用 Grok 自动翻译帖子（翻成 X 的界面语言），正文上面一条「翻译自 英语 · 显示原文」（显示原文时只剩「显示翻译」），右边一个「关于自动翻译」。
    没登录时只有一个「显示翻译」，点了弹登录框，这种不算有翻译、不出下面的选项，也不替用户去点。
    这条帖子有翻译条时，卡片里多一行「原文 / 译文 / 双语」：译文只写译文，上面一行小字照抄 X 的「翻译自 英语」；双语是原文在上，下面隔一条线写译文（18px，比原文小一号）。
    默认跟网页上显示的一样。译文里原文中蓝色的 @某人、#话题、链接原样出现的照样标蓝。
    网页上显示着原文时，选了「译文」「双语」才去读：替用户点一下「显示翻译」，等正文换过来（X 现取译文，最多等 8 秒）读完，再点回去；没读到时提示在 X 上点「显示翻译」再试。
    网页上显示着译文时，原文同样切过去读完再切回来（`readOther`）；切不过去时只写译文，不给「原文 / 双语」。
    认翻译条不看文字（随 X 的界面语言变）：正文 `[dir=auto].whitespace-pre-wrap` 前面紧挨着的一块，没有链接、图片，有一个不是 X 按钮组件（没有 `data-slot`）的按钮（切换），
    还要有点开对话框的 X 按钮（「关于自动翻译」）或者按钮外面的一段字（「翻译自 英语」，显示译文时才有）。只认这条帖子自己的正文，引用的帖子照旧写原文。
    实测脚本 `work/xtrans/t_xtrans.py`（Chrome for Testing 加载仓库里的插件，没登录 X）；登录后的两个方向（显示译文时读原文、显示原文时读译文，读完切回去）在 Aside 里登录的 X 上验过（2026-12-29 改成从网页读以后，只在换上翻译条的模拟页上重测过）。
  - 从网页上读的实测脚本 `work/ximg-dom/t_dom.py`（17 种情况，和网页截图对照）、`t_edge.py`（不在这一页、展开不了、译文、旧版标记、打开的长文）。
- Threads、Instagram 的帖子做成图片（2026-12-30 加，用户群要的）：按钮、右下角的卡片、画法和 X 的一样（`xcard.js` 的 `cardHTML`），数据由站点模块的 `card` 读，按钮放哪由 `toolSlots` 说。
  - 位置：分享后面；有下载按钮时排在下载后面（`content.js` 的 `scanTools`）。Threads 每条都有，只有文字的也有；引用的帖子有自己的操作栏，做的是引用的那条。
    Instagram 是信息流、打开的帖子（`/p/`、`/reel/` 页和弹窗），图片、视频都算；`/reels/` 那竖的一列不放（往下滑时网址先换，认不准）。右键菜单两家也有。
  - Threads 从网页上那条帖子读。网页上只有用户名，没有显示名：名字下面写「Threads」，不把用户名再写一遍。赞和回复是「10.6K」「46 万」这种缩写，照写。
    正文每一段是一个 `span[dir=auto]`，并排在同一个父元素里；只认时间后面、图片和操作栏前面的，「已置顶」、话题、「翻译」、视频上标的人名不算。
  - Instagram 信息流里的文字是折叠的、多张图也只有一两张在网页上，所以用整条帖子的数据：先问接口（`readItem`，和下载图片同一个），没登录时接口不给，
    从网页里的 JSON（`script[type="application/json"]`）找同一条，再没有就取一次帖子页。读回来的图要有网页上正显示着的那张才用（弹窗里翻到下一条时网址先换）。
    下载图片的菜单也跟着受益：没登录时整条帖子的图都列得出来。作者关掉赞数显示的，接口照样回数，不画。
  - 多张图、视频的封面全画进宫格，最多 20 张，和 X 一样能切「填满 / 原比例」。没有译文选项。
- 文章存成 Markdown（`lib/article.js`、`lib/zip.js`）：公众号文章（`#js_content`）和 X 长文章（`.x-article-body`；单独的 `/article/` 页从封面图起整栏都算，文章嵌在帖子里的 `/status/` 页整条帖子都算、这条帖子不出「做成图片」，网页上没有时间时日期从帖子编号算）停在上面出「存成 Markdown」，别的网页从右键菜单存
  （取 `<article>`、`<main>` 里段落文字最多的一块）。读排好版的 DOM 转 Markdown（标题、加粗斜体、链接、列表、引用、代码块、表格、图片说明；藏起来的不要），文件头写 YAML（标题、作者、日期、来源）。
  X 同时在用两套网页，给哪一套由 X 定（2026-12-28 用户群里有人还是旧版，长文存不了）：旧版长文的正文是 `data-testid="twitterArticleRichTextView"`、标题是 `twitter-article-title`（不是 h1，正文里的 h1 是小标题），
  帖子正文是 `tweetText`，「显示更多」在正文外面，引用的帖子不是 `<article>` 而是一块 `role="link"`。两套都认（`x.js` 的 `ARTICLE_BODY`、`article.js` 的 `quoteOf`）；旧版只在照着这些标记写的模拟页上测过。
  X 的普通帖子也能存（2026-12-28 加，用户群反馈；原来右键去存报「没找到文章」）：打开一条帖子（`/status/` 页）停在它上面出「存成 Markdown」，信息流里从右键菜单存点的那条（帖子的链接上也有这一项）。
  从网页上读，不用接口（接口读不到私密帖子、长帖只给前一段；当前账号在网页上看得到的都能存）：正文、图片、视频的封面（链接到帖子）、链接卡片、引用的帖子（写成引用；X 在引用框里只放长帖的前一段、也不给「显示更多」，长度接近 280 时在末尾加「…」链接到原帖，可能多标）；t.co 短链换成 `title` 上原来的地址。
  折叠的长帖先替用户点「显示更多」再读，8 秒没展开就报错、不存半截；网页上显示着译文时译文和原文都存（切到原文读完再切回来）。信息流里的长文卡片正文不在这一页上，提示打开文章再存。
  有图片时后台把图片取下来（不带 cookie 和来源，微信的图片带了别的网站的来源会被换掉），和 Markdown 一起打成不压缩的 zip（`images/01.jpg`…）；没有图片就是一个 .md。
  完成卡片上还能「只下载 .md」（图片用网上的地址）和「复制 Markdown」。下载走网页上的 `<a download>`，存到浏览器的下载文件夹，不用 `downloads` 权限。
- 存网页（`lib/snapshot.js`，2026-11-28 加）：右键菜单「把这个网页存下来」，工具栏面板「这个网页」卡片右边「存下 › 存成网页」（Captae 没开、没装时也有）。
  整个网页定格成一个 .html：样式表、图片、字体、视频和 canvas 当时的画面都放在文件里（data URL），网页自己的脚本全部去掉，加 CSP `script-src 'none'`，断网用哪个浏览器都能打开。
  Captae 开着就放进素材库（`kind` 是 `page`，文件放「文稿 › Captae」，改过保存位置就放那里，缩略图是当时的画面），没开就存到浏览器的下载文件夹。
  交给 Captae 的路：插件经宿主一块一块地写进 `<数据目录>/incoming/<会话>/`（宿主一条消息最多 8 MB，按 100 万个字、6 MB base64 分块，不在代理对中间切开，每块 `toWellFormed`），
  写完 `web-import`，宿主转给桌面端 `/v1/web/import`，桌面端挪文件、入库（`web.rs`，见下面「放进素材库」）；没交完的暂存放了一天以上，宿主启动时删。
  交给 Captae 没成、改存到下载文件夹时发 `web-cancel` 删掉暂存。
  - **编号由后台发**（`lib/saves.js`，2026-12，安全扫描 F11）：网页部件先发 `web-begin`，后台只给用户正看着的那个标签页发编号，一个标签页同时只有一份；之后只收 `page.html`、`thumb.jpg`，
    最多 512 MB、10 分钟 30 次。原来编号由网页部件自己起、写什么都收：网页所在的进程被攻破时，能一直往硬盘写、把任意文件放进素材库、让 Captae 打开任意一个复刻。
    复刻整站的定格版、大纲也一样，只收正在录的那一次的 `snapshots/pNN.html`、`outline/pNN.json`；列出素材库里的复刻、拿回放地址这些只有面板能问，网页部件只能打开自己刚复刻好的那个。
  - 替网页部件取图片、样式（`fetchFor`，F18）：每一跳都查，公网的网页不能借跳转读内网的地址，最多 8 跳，边读边限大小（30 MB，文字 20 MB）。
    截图（`shotOf`，F26）之前、之后都核对发消息的标签页还在前面，不是就不给。
  - http:// 的网页里没有 `crypto.subtle`、`crypto.randomUUID`，存网页里要用的哈希写死成常量（测试会核对和脚本对得上）。
  - 放进素材库（存网页、复刻整站共用，2026-11-28 改）：桌面端收到 `/v1/web/import` 先回话、在后台挪文件（保存位置在另一块盘上时要复制，1 GB、上千个文件的整站要好几分钟，
    原来插件 120 秒没等到回话就当失败、发 `web-cancel`，和桌面端的复制同时进行，留下半份或者「入库了但插件说失败」）。最多等 3 秒，挪完了回 `{id}`，没挪完回 `{pending: true}`，
    插件（`background.js` 的 `webImport`）每秒再问一次，最多 30 分钟。同一个会话问几次都行：开始挪时暂存先改名成 `<会话>.importing`，挪到一半失败删掉挪过去的半份、改回原名等插件重试；
    挪完写 `<会话>.done`（素材编号），插件没收到回话再问时照样回这个编号，不会说失败、也不会再放一份。`web-cancel` 删暂存时留一个 `<会话>.cancelled`，取消以后才到的块宿主不再写。
    这些标记和暂存一样，放了一天以上由宿主启动时删。
  - 交给宿主、写进文件的字符串先 `toWellFormed`、按码点截（简介 2000 个字）：截在 emoji 中间的字符串写进 JSON 是 `\ud83d` 这种转义，serde_json 读不了。
  - 先往下滚一遍再滚回来（懒加载的图片、滚到才出来的内容），每屏停 0.28 秒，最多 20 屏；滚回去以后等 DOM 0.4 秒没有变化（最多 2.5 秒）再复制。
    滚一遍会打乱跟着滚动走的动画（anthropic.com 的 logo 往下滚时收成「A\」，首屏视频上的字滚回来要过几秒才出；ambi.ai 中段的水面滚走就不画），所以：
    滚之前记下第一屏元素的属性，滚的时候每屏记下视野里元素的属性和 canvas 的画面；复制以后第一屏改回点「存网页」那一刻的样子，下面的改回最后一次在视野里时的样子。
    `position: fixed` 的元素不记（「回到顶部」这类滚了才出现的按钮）。
  - 克隆进一个不显示的文档，原网页一点不动；原网页和克隆的元素按顺序一一对应，从原网页读当时的状态：`img` 用 `currentSrc`（去掉 `srcset`、`<picture>` 的 `<source>`）、
    懒加载的真地址、表单里填的（密码不存）、开着的 Shadow DOM（写成 `<template shadowrootmode>`）、同源 iframe（存进 `srcdoc`，最多套两层）。
  - 样式从 `cssRules` 读（X、很多 React 网站用 `insertRule` 写样式，`<style>` 里没有文字），读不了的跨域样式表和 `@import` 由后台取原文展开，`url()` 都换成绝对地址。
    字体只放浏览器加载过的（`document.fonts`），一个字体有 woff2、woff、ttf 几种格式时只放一种：apple.com 全放有 35 MB。同一个文件被几个字体名共用时，有一个用到就放。
  - Shadow DOM 的 `adoptedStyleSheets`：几百个组件共用一张表（reddit.com 一张 283 KB 的表用了 413 次，全写出来 126 MB），用了 3 次以上的只存一份，
    打开时由一小段脚本建成 `CSSStyleSheet` 挂回去。这是文件里唯一能运行的脚本，CSP 只放行它的 sha256。样式里出现两次以上的大图用 CSS 变量只存一份（aside.com 一张背景图写了 24 遍，47 MB 降到 4 MB）。
  - 视频的画面依次试：直接画；跨域没写 `crossorigin` 的，同一个地址开一个带 `crossorigin` 的视频跳到同一刻再画；后台把整个视频取回来（30 MB 以内）在本地播；
    再不行，整个在视野里的用截图里那一块。canvas 在网页画完的那一帧里读（WebGL 画布出了这一帧就清空），读出来是空的（不在视野里就不画）时用滚动时记下的那一帧，放成 canvas 的背景图。跨域 iframe 读不到里面，在视野里的同样用截图。
  - 没注册的自定义元素加记号（`data-captae-undef`），样式里的 `:defined`、`:not(:defined)` 改成看记号：存下来的网页不运行脚本，组件全都没注册，不改的话 Reddit 这类网站的组件一直藏着。
  - 外部 SVG 图标文件（`<use href="sprite.svg#icon">`）取回来，用到的图标放进文件。不加 `<base>`：地址都换成了绝对地址，加了以后 SVG 的 `url(#id)` 遮罩、渐变会指到原网站，页内锚点也会跳走。
  - 大小：超过 800 KB 的 PNG 转成 WebP（小一半以上才换，动图 PNG 不转）；单个文件超过 15 MB 不放；总量超过 60 MB 先把大照片压成 WebP，还超就留网上地址。
  - 参考了 open-design 网页剪藏插件（`clipper/capture.js`，Apache-2.0）的思路，代码是照这一节重新写的，没有复制。
  - 已知做不到：还没滚到、无限滚动的下半截；关着的 Shadow DOM；不在视野里的跨域 iframe；动画、轮播、自动播放的演示只存保存那一刻；要带来源才给图的防盗链网站，图片留网上地址。
- 复刻整站（`lib/clone.js`、核心库 `site.rs`，2026-11-28 加）：右键菜单「复刻整站…」，工具栏面板「存下 › 复刻整站…」（要 Captae 开着）。
  和存网页不同，录下的是原网站本身：打开时 Captae 在这台电脑上回放，原网站的脚本照样运行，能点、能翻到录过的其他页，接口数据、POST 的返回也是录下的那一份。
  - 卡片先问录多少：「只这一页」（默认）或「也录链接到的同站网页」（第一页上同源的链接，按出现的顺序，最多 30 页；不跟登录、退出、注销、退订、删除、购物车、账号设置、下载文件和图片。
    路径加参数、链接文字一起看（`clone.js` 的 `skipLink`）：退出写在参数里的也拦，MediaWiki 的 `Special:UserLogout`、phpBB 的 `ucp.php?mode=logout`、`?action=logout`；
    原来只看路径，录同站网页时会点到退出链接，把用户从原网站登出）。
  - 录：开一个和原窗口一样大的录制窗口（不指定位置：Chrome 要求窗口至少一半在屏幕里），用 Chrome 的调试接口（`chrome.debugger`，manifest 加了 `debugger` 权限）
    打开网页、从头滚到尾再滚回来、等网络安静下来。录的时候绕过网站自己的 Service Worker；缓存照常用（关掉缓存时每个请求都带 `Cache-Control: no-cache`，不像平常浏览），
    从缓存拿的响应 `Network.getResponseBody` 也读得到原文。
    每个请求记方法、网址、请求体的 SHA-256、状态码、Content-Type、跳转去哪，206 的另记 Content-Range（`cr`）；同一个请求（几页共用的脚本）只存第一份。不录 data:、blob:、WebSocket、超过 50 MB 的响应，总量到 1 GB 自动停下保存。
    文件名（`files/<主机>/<路径>`）里三个系统都不许的字符换掉，Windows 的保留设备名（带扩展名也算：`nul.js`、`aux.css`、`con/`，看第一个点前面那段，和 `util.rs` 的 `reserved_name` 一样）加 `_` 前缀；
    回放、AI 复刻都按清单里记的名字找文件。第一页以后的页没录成（人机验证没过）跳过这一页、记进 `skipped`，前面录到的照样存。
    跳转到已经录过的页（`/old` → `/about.html`）只记跳转，不再算一页；跳回自己的 307（Chrome 内部的跳转）不记，回放时会转圈。
    录制时浏览器顶上有 Chrome 的「正在调试」横条，录完消失；用户点横条的「取消」、关掉录制窗口，当成「停止并保存」。
    碰到人机验证页（Cloudflare 的「Just a moment…」「请稍候…」，看 `window._cf_chl_opt` 和 challenge-platform 的脚本）不录：断开调试接口、在录制窗口里重新打开，
    卡片说「在录制窗口里完成验证」，最多等 2 分钟，过了以后连上从头录这一页；没过就报「网站要人机验证，两分钟内没有完成」。
    （无界面的测试浏览器里 openai.com 对第二次访问一律给验证页、自动检查也过不去，这条路只能在真浏览器里由人走一遍。）
  - 交给 Captae：边录边经宿主写进暂存文件夹（`files/<主机>/<路径>`，和存网页同一套分块），每页录完在录制窗口里跑一遍存网页做定格版（`snapshots/pNN.html`）、记网页大纲（`outline/pNN.json`，`lib/outline.js`，给「用 AI 复刻」用）、截整页图（`shots/pNN.jpg`），
    最后写清单 `captae-site.json`（字符串都先 `toWellFormed`；核心库读清单时也把孤立的代理项转义换成 U+FFFD，旧版录的照样打得开），`web-import` 放进素材库：
    `kind` 是 `site`，文件夹放「文稿 › Captae › <标题> <日期>」，`format` 存页数（表结构不改），缩略图是第一页的第一屏。
    暂存只在用户点「取消」时删（先等还在写的块写完再 `web-cancel`）；录的时候就失败了（录制窗口打不开、第一页人机验证没过、什么都没录到）没有能放进去的，也删。
    录完以后放进素材库没成（录的几分钟里 Captae 退出了、崩溃或者更新重启了，连不上宿主）暂存留着，卡片「还没放进素材库」说清楚原因，
    「打开 Captae 并放进素材库」重交一次（`clone-retry`，宿主 `web-import` 带 `launch`，Captae 没开就打开它；清单还没写进去的先写）、「不要了」删掉暂存（`clone-discard`）；
    没人管的一天以后由宿主删。清单写进去了的另记在 `chrome.storage.local` 的 `cloneKept`，插件后台被 Chrome 停掉再起来也能重交。
  - 回放（`site.rs`）：在 127.0.0.1 的随机端口起一个小服务（同一个复刻再打开用同一个端口，Service Worker 已经注册过）。第一次打开回引导页，注册 Service Worker、刷新一次；
    之后网页发出的所有请求（主站的、别的域名的）都由 Service Worker 按「方法 + 网址 + 请求体 hash」问回放服务要录下的那一份：网址一样的里面请求体一样的优先，
    结尾斜杠的另一种写法、HEAD 当 GET 也认；网页里的请求找不到时按同路径、参数最接近的回（时间戳参数每次都不一样），打开网页时不这样猜。
    没录到的回 404、不联网（统计、追踪不会把访问报回去）；没录到的网页给一页说明和「打开原网页」。
    主站 HTML 只改 `<script>`、`<style>` 外面的标记：`href`、`action`、`formaction` 里指向原站自己的绝对地址改成相对地址（点链接留在本机），去掉 CSP 的 meta 和 `integrity`。
    脚本里面不动：Next.js 这类网站把页面数据写在脚本里、按字节数分段，改了长度整页报错（aside.com 回放出来是「This page couldn't load」）。
    回放的主站 HTML 加 `frame-src 'self' data: blob:`：别的网站的 iframe（统计、嵌入的视频）里的网页不经过 Service Worker，不挡就会直接联网。
    只认 `Host: 127.0.0.1:<端口>`（挡 DNS 重绑定），不加 CORS 头。网页自己注册 Service Worker 时也给它我们的。
    **网页读不到的，回放时也读不到**（2026-12，安全扫描 F5）：在真网站上，跨域的图片、脚本网页只能用、不能读内容；Service Worker 自己造的回应没有这层检查，复刻的网站里的脚本一读就读到了，
    录的时候带着登录状态，里面可能有别的网站的私人数据。所以清单里每条多记 `cx`（录的时候网页读不读得到，看请求的模式和 CORS 头），读不到的由 Service Worker 从**另一个 127.0.0.1 端口**（另一个源）取，
    浏览器给网页的就是读不了的「不透明」回应；那个端口和 `/__captae/r` 都要只有 Service Worker 知道的钥匙，网页自己来问一律不给，清单、定格版、大纲也不给网页里的脚本读（定格版带沙盒的 CSP 打开）。
    WebSocket 用 CSP 拦掉（`connect-src` 只留 http、https、data、blob）。旧版录的没有 `cx`，按类型猜（`Site::readable`）：跨域的 JSON、HTML、XML 照旧给（浏览器不把这几种交给不许读的网页，录得到就是读得到），用 fetch 读别的类型的不给；个别页面会缺东西，重新复刻一次就好。
    拦不住的：网页里的脚本让整个标签页跳去别的网站（能把它自己域名的数据带出去，和它在真网站上能做的一样）。
    访问令牌（2026-11-28 加）：每次起服务生成一个随机令牌，`open()` 给的是入口地址 `/__captae/enter?t=<令牌>&to=<第一页>`，服务端换成 `captae_site_<端口>` 这个 HttpOnly、SameSite=Strict 的 cookie
    （cookie 不分端口，同时开着几个复刻时各用各的名字）再跳到 to（只许本机路径），之后每个请求都核对 cookie 或者 `x-captae-token` 头（插件的 AI 复刻页读清单、截图用）。
    Service Worker 的同源请求、导航、SW 脚本本身都带 cookie。没带的回 403，打开网页时给一句「要从 Captae 打开」。原来只核对 Host，Captae 开着时这台电脑上别的程序、别的账号连端口就读得到
    `/__captae/manifest`、`/__captae/r?u=…`（复刻时带着登录状态，私密页面也录下来了）。同一次运行里再打开同一个复刻，端口和令牌都不变。
    视频（2026-11-28 加）：Chrome 放 `<video>` 先要 `Range: bytes=0-`，原来照录下的 206 回、没有 Content-Range，Chrome 当成放不了（mp4、webm 都是 MEDIA_ERR_SRC_NOT_SUPPORTED）。
    现在 Service Worker 把网页请求的 Range 放在 `x-captae-range` 里转过去，也把回话的 Content-Range、Accept-Ranges、Content-Length 带回来；
    录下的是完整文件（200，或者 206 但 `cr` 从头到尾；旧版没记 `cr` 的当完整的）时没要 Range 回 200 整个，要了按那一段回 206 + Content-Range，
    只录到一截的只回落在这一截里的，别的 416（和桌面端 `media_server.rs` 同一套 Range 解析）。
    回放服务另外给 `/__captae/manifest`、`/__captae/snapshots/`、`/__captae/shots/`、`/__captae/outline/`（AI 复刻读这些）和 `/__captae/project/`（AI 写的工程，按普通网站给）。
  - 打开：素材库里「在浏览器中打开」（`site_open`，用默认浏览器），插件完成卡片上的「打开」（宿主 `web-open` → 本机接口 `/v1/web/open`，在这个浏览器里开新标签页），都用带令牌的入口地址；
    `/v1/web/open` 另回 `base`、`token` 给 AI 复刻页。详情里另有「打开定格版」，原网站的代码回放不了时看它：清单里各页第一个真存成了的定格版（`site_snapshot`），都没存成就不出这个按钮。
    浏览器不支持 Service Worker（Safari 的私密浏览）时引导页给定格版的链接。
  - 参考了 open-design 的 web-clone 技能（MIT）里 `mirror-site.mjs` 的思路（真浏览器滚一遍、按真实发生的请求镜像），它录完网址再取一遍、只取同源的 GET，
    数据从接口来的网站复刻出来是空的；这里用调试接口拿浏览器真拿到的响应，跨域的、POST 的都有。代码是照这一节重新写的。
  - 实测（2026-11-28，无界面的 Chrome for Testing，回放时把 127.0.0.1 以外全挡住）：本机测试网站（接口数据、POST、跨域脚本和图片、懒加载、跳转、三页互相链接）21 项全过；
    anthropic.com、aside.com、ambi.ai、hark.com、apple.com 第一页录下来、断网回放，网站自己的脚本都在运行（轮播、动画照常），没有页面报错，回放的页一个请求都没漏到网上；
    录一页 27–45 秒、7–40 MB。openai.com 见上面的人机验证。
  - 已知做不到：WebSocket、服务器推送；跨域 iframe 里的网页不经过 Service Worker（挡掉，断网时是空的）；依赖当前时间、随机数、登录后实时数据的内容回放时可能不一样；
    检查 `location.hostname` 的网页（只许在自己域名上运行）；没录到的交互（没点过的弹窗、没搜过的词）没有数据；开着开发者工具时 Chrome 不让录；
    录的时候没读完的视频（Chrome 边放边读，录完关窗时还没读完的那个请求不算录到）和超过 50 MB 的视频回放不了，只录到前面一截的只放得出那一截。
- 用 AI 复刻成可改的工程（插件页 `popup/ai.html`，源码 `apps/desktop/src/extension-popup/ai/`，2026-11-28 加）：把复刻过的网站重写成干净、可改的静态工程
  （`index.html` + `styles.css`，交互确实要时加 `script.js`），写进复刻文件夹的 `project/`。2026-11-28 用户选定的做法：Captae 经本机 magpie 的模型网关自己调模型，
  不启动 coding agent、不执行命令，只写这个工程的文件夹。
  - 入口：复刻完成的卡片上「用 AI 复刻…」、工具栏面板「存下 › 用 AI 复刻成可改的工程…」，都只在找得到 magpie 时出现（宿主读 `~/.config/magpie/gateway.json` 的 `addr`，
    `MAGPIE_ADDR` 优先，`[::]`、`0.0.0.0`、只写端口（`3425`）换成 127.0.0.1，IPv6 地址加方括号（`[::1]:3425`）；插件页再请求 `/v1/models`）。
    读回放服务的清单、截图、大纲时令牌放在 `x-captae-token` 头里，截工程的图、「打开工程」用入口地址 `/__captae/enter?…&to=/__captae/project/…`。素材库里有工程的整站，详情多「预览 AI 复刻的工程」「在访达中显示 AI 复刻的工程」。
  - 页面：选复刻过的网站、哪一页、magpie 里的哪个模型（只列能看图的，记住上次选的），点「开始」。上面一行状态（affectUI ThinkingLoader）和步骤（`StepTimeline`），
    下面原网页和 AI 复刻的两张整页截图并排、一起滚。写着「网页的截图和文字会发给 magpie 里选的模型，用的是 magpie 里的额度」。
  - 做法（`ai/engine.ts`）：整页截图切成最多 6 张（每张约 1600 CSS 像素高、宽缩到 1280 以内），连同网页大纲（缩进的文本：标签、位置大小、和父元素不一样的样式、文字、图片和链接，
    最多 2500 行、18 万字）、能用的图片和字体（`assets/…` 的名字）发给 `/v1/chat/completions`（流式，说明只写英文），要求只输出 `<<<FILE 路径>>> … <<<END FILE>>>` 格式的文件。
    写进 `project/`（宿主 `site-project` → 本机接口 `/v1/site/project`；引用到的图片、字体按原网址从录下的文件复制，内联 SVG 写成文件。
    一次新的复刻写第一轮时 `fresh`：已有的 `project/` 整个移进系统的废纸篓（桌面端启动时把 `library_cmds.rs` 的 `move_to_trash` 交给核心库，`web::set_trasher`），
    同一次复刻里后面几轮和最后写回最好的那一轮 `clear`，直接覆盖这次写的；已经有工程时页面上说一句「旧的会整个移到废纸篓」。原来每轮都直接删掉重写，再跑一次会不打招呼清空以前的工程），
    开一个小窗口按录的时候的宽度截整页（调试接口，`aiShot`），和原网页的截图对照：都缩到 320 宽、8×8 一格，颜色差得多的格子算不同，高度不一样多出来的都算不同。
    差 3% 以上就把上一轮的文件、新截图（不同的地方框成红色）和最不一样的几段发回去，整份重写，最多 3 轮，留下差得最少的那一轮。
  - 已知：只做一页；只出静态 HTML / CSS；WebGL、canvas 动画、视频只能放封面或色块；对照只看像素，文字换了行、字体略有不同也算不同。
- **我的 Captae 服务器**（1.0 第 3 阶段 D；`lib/server.js`、`background.js` 的同名一节、面板的 `Server.tsx`；服务器那头见 17.3）：插件连到用户自己部署的服务器，把下载交给它。
  - 连接：面板里填地址 → 后台读一次 `<地址>/auth/state`（认得出是 Captae 服务器、已经有主人才往下走；这一下不带令牌，可以跟跳转，http 被反向代理转到 https 时用转过去的地址）
    → 生成验证值（32 个随机字节）、挑战值、配对码，**面板先把配对码显示出来** → 用户点「打开服务器的页面」（`/connect?challenge=…`）→ 后台每 2 秒拿验证值取一次令牌，最多等 10 分钟。
    分两步是因为浏览器一打开新标签页面板就关了：码要在那之前让人看到；再点开面板还是配对码那一块（状态 `pending`）。主人点「不允许」（403）马上停。结果（连上了、被拒绝、等太久）面板下次打开时说一次。
  - 存在哪：令牌和服务器地址在插件自己这个源的 IndexedDB（`lib/vault.js`，库 `captae-vault`）：网页里的部件跑在网页的源里，够不着。
    不放 `chrome.storage.local`：那里网页部件默认能直接读写、不经过后台的消息，拿到部件环境的脚本就能读走令牌、把服务器的地址换掉。
    Chrome 140 起后台启动时另外用 `storage.local.setAccessLevel` 把它对部件关掉（没有这个接口就跳过）；清单最低支持到 Chrome 111，所以令牌不指望这一道。
    1.0 发版前存在 `storage.local` 的 `server` 里的，升级后第一次启动搬进去，之后那里再出现的 `server` 一律不认、见到就删。
    选的去向（`dest`）还在 `storage.local`；等的那段时间验证值在 `chrome.storage.session`（只在内存里，服务进程被停掉再醒来接着等）。
    令牌只放在发给这台服务器的请求头里，不进网址、不进日志、不发给面板和网页部件；发给服务器的请求一律不带浏览器里的 Cookie、不跟跳转。
  - 服务器连不连得上是记着用的：问一次 `/ext/v1/me`（最多等 4 秒），结果记在内存和 `storage.session` 的 `srvLast` 里（没有令牌；连着的记 10 分钟，连不上、被撤销的 15 秒）。
    网页部件每次加载、清晰度菜单、点下载只看记着的那一份，不为它等网络，过期了在后台另外问（`peek`、`sure`；只有记着「连着」却过期了的，点下载时当场问一次）；
    面板打开时当场问、最多等 0.8 秒，没等到先画记着的，问到了再换上（`soon`，面板再发 `server-state` 要结果）。
    每处都当场问的话，连过的服务器够不着时（局域网地址、电脑带出门）每开一个网页、每点一次下载都要先等 4 秒；按用量计费的平台上还会让它一直醒着。
  - 权限：清单里本来就有所有网站的主机权限，没有加新的。用户把插件的网站访问权限收紧过时，面板在点「连接」的那一下按填的那个源单独申请（`chrome.permissions.request`）；
    填的是 http 时连同一个主机的 https 一起申请（连接时会跟着反向代理的跳转把地址换成 https 那个源，之后的请求都发给它）。
  - 去向（`lib/server.js` 的 `pickDest`，`background.js` 的 `where` 调它）：没连过、正在连 → 这台电脑；服务器连着、选的是「我的服务器」→ 服务器；
    别的（选的是「这台电脑」，或者服务器连不上、在服务器上被撤销了）：电脑上有 Captae（开着、没开都算）→ 这台电脑，没装 → 服务器。
    服务器连不上而电脑上又没有 Captae 时也交给服务器：只用服务器的人该看到「连不上你的服务器」那张卡，不是「先装 Captae」。
    面板里选一次记住；网页上的清晰度菜单不让选，只在最下面一行写这次下到哪（`content.js` 的 `destLine`，样式 `.cx-dest`）。
  - 交给服务器的只有下载这一条线：加任务、进度、取消、停止并保存、查下载过没有（查的是服务器的素材库，点「下载过了」打开服务器的网页）。
    服务器上的任务编号加上 `SRV_BASE`（10¹²）再给面板和网页部件，和本机的不会撞，后台按编号知道该问谁。发给 AI、字幕、存网页进素材库、复刻整站还是本机的 Captae 做；
    读清晰度本机的 Captae 连着就照旧问它，只有服务器时不读，给常用的几档。
  - 登录状态：交给服务器的下载不带浏览器里的 cookies。用户在面板里对着当前这个网站点「交上去…」、看过确认页（交的是什么、交给谁、拿去做什么）才交，
    只交这个标签页的网站主域名下的（`/ext/v1/cookies`，服务器那头再按域名筛一次，17.4），什么时候交过记在 `storage.local` 的 `srvGiven`。
    面板交的时候带上确认页上显示的那个网站，后台和标签页现在的网站对不上（确认页开着时标签页换了网站）就拒掉。
  - 连不上、被撤销：面板上服务器那一块写清楚（撤销了的给「重新连接」，地址已经填好）；网页上点下载时右下角出一张卡片说是哪台。「更多 › 断开这台服务器」把令牌从浏览器里删掉。
    中间那一层（反向代理、Cloudflare Tunnel、平台）回的 502 / 503 / 504 / 520–524 也算连不上（`gatewayStatus`，和手机客户端 `captae-remote` 的 `gateway_status` 一个分法），
    不当成服务器拒了这个请求：服务器自己给插件的那几个地址不回这些状态码。
  - 只认面板的消息（连接、取消、断开、换去向、交登录状态、`server-state`、「带上这个网站的登录状态」的开关 `login`）后台核对发的人是插件自己 `popup/` 下面的页面：
    网页里的部件不能替用户做这几件事。`state` 消息里服务器那几样（地址、去向、登录状态交没交过）也只回给面板。
    `settings` 消息网页部件也在发（记住清晰度、卡片配色），只收设置表里的 5 个键、类型要对（`lib/settings.js` 的 `settingsPatch`），别的键丢掉：不能借它改去向这些只该面板改的东西。
    剩下的口子：Chrome 140 以前，拿到部件环境的脚本还能直接写 `storage.local` 的 `dest`、`loginOff`、`srvGiven`；地址和令牌碰不到，最多是把下载改到用户自己的服务器、或者改一个开关。
  - http 的局域网地址连得上（后台服务进程直接请求，不受网页混合内容的限制），令牌和交上去的 cookies 是明文传的，面板上有一句提醒。
- 嗅探规则和界面都是独立写的，没有复制 cat-catch（GPL-3.0）的代码，所以可以用 MIT。

## 9. 桌面端界面（`apps/desktop/src/`）

```
main.tsx              入口：先装演示后端（只在带 ?mock 时），取启动快照，再画界面；#/login-bar 只画登录窗口的工具条
theme.css             颜色、圆角、阴影、曲线等变量（:root），affectUI 的主题桥（--aui-*），窗口骨架和各页面共用的样式
components/ui/        affectUI 免费组件，原样不改（AFFECTUI-SOURCES.json 记着来源）
parts/index.tsx       自己写的小部件：logo、进度条、步骤时间线、倒计时、状态互换、站点图标……
shell/                窗口骨架、侧栏、顶栏、登录窗口工具条、全局动作（事件分发、打开弹窗）
pages/                下载、素材库、AI 助手、浏览器插件四页，各页的子目录放这一页的部件和逻辑
dialogs/              设置、上手引导（onboarding/）
lib/                  和后端通信（bridge.ts：invoke + 事件）、状态（store.ts）、路由、类型、格式化
i18n/                 多语言：t()、tx()、词表（locales/<语言>/<分册>.json）、存下来的站点名（sites.ts），见第 13 节
extension-popup/      插件工具栏面板的源码
dev/                  演示后端（mock*.ts）和演示图片，不进正式构建
assets/               字体（Geist）、上手引导的剧照、站点图标
```

- **路由**：单页应用，用网址的 `#` 记当前页面（`#/downloads`、`#/library?asset=5`、`#/downloads?t=12`、`#/downloads?paste`）。
  后端（插件、命令行要求打开某个页面）通过 `window.captaeGo("/library?asset=5")` 跳过来；桌面端 `--page library` 直接打开某一页。旧界面的地址（`app-library.html#asset=5` 这类）后端也认。
- **和后端通信**：只用 `@tauri-apps/api` 的 `invoke` 和事件 `captae://event`（任务进度、设置、嗅探、剪贴板、登录……），`withGlobalTauri` 关着。
  `@tauri-apps/api` 的小版本要和 Rust 的 `tauri` 一致（现在都是 2.11：前端 `~2.11.1`，Rust 2.11.6），`cargo tauri build` 会核对，对不上就不打包。
- **用默认程序打开**（`open_path` → `Core::openable`，2026-12-03，安全扫描 F5）：素材库的「播放」、复刻整站的「打开定格版」。只开两条都满足的：
  在素材库里（是一条素材，或者在复刻整站的文件夹里）或者在保存位置下面；是视频、声音、图片、字幕、文字稿（txt、md、pdf），`.html` 只认存下的网页和复刻整站里的定格版。
  符号链接按它指到的真文件算，文件夹不开（macOS 的 `.app` 也是文件夹）。原来什么路径都交给系统。
- **asset 协议**（页面读本机的缩略图、预览视频）：`tauri.conf.json` 里范围是空的，`src-tauri/src/asset_scope.rs` 启动后按需放行：缩略图目录、各个保存位置（影片 / 音乐 / 图片下的 Captae、设置里选的），
  素材所在的那一层文件夹在素材库列表加载、打开某条素材、下载完、改保存位置时放行。数据目录本身不放行（里面有 `control.json` 的令牌）。
  视频、声音、图片素材不在保存位置里时（拖进来的本机文件、AI 助手给的路径）只放行这个文件本身（`allow_file`）：拖进一个 `~/a.mp4` 不该让页面读到主目录第一层的别的文件（sdown 放行的是整个文件夹）。
  管不到的一处：系统拖放松手时，Tauri 自己（`manager/window.rs`）先把拖进来的路径放行，文件只放行文件，**文件夹连子文件夹整个放行**，在页面收到事件之前，拦不住也撤不掉
  （范围只能加；`forbid` 优先，会连导入的素材一起挡住）。这是 Tauri 一直就有的（这一批之前把文件夹拖到窗口上也一样）。要彻底收紧得换成自己的协议读本机文件，以后再说。
- **演示后端**：在浏览器里带 `?mock` 打开时代替 Captae 的后台，给截图和检查界面用，正式构建里没有（`lib/bridge.ts` 的 `setupMock` 只在开发服务器和演示构建里加载）。
  常用参数：`?mock`（下载页各种状态）、`?mock=empty`（第一次打开）、`&still`（停住计时，截图用）、`&open=settings|onboarding`、`&side=off`、`&clip`（打开时问一次剪贴板）、`&many`（插件找到一大堆）、`&wait`、`&notice`、`&browser=chrome`、
  `&rec`、`&fails`、`&bili=parts`；素材库 `&whisper`、`&fail`、`&ltask`；AI 助手 `&agent=new|idle`、`&calls=login`；插件页 `&ext=off|gone|fix|nohost|nohost-on`、`&extfrom=arc`；
  登录工具条 `#/login-bar&bar=verify|insecure|other`。完整的列在 `dev/mock.ts`、`mock-library.ts`、`mock-agent.ts`、`mock-extension.ts` 开头。
- **构建**（都在 `apps/desktop` 里，先 `npm ci`）：
  - `npm run build`：tsc 检查 + 正式构建到 `dist/`，Tauri 打包时嵌进程序（`tauri.conf.json` 的 `beforeBuildCommand` 会自动跑）。
  - `npm run build:mock`：演示构建到 `dist-mock/`，打成单个 HTML（vite-plugin-singlefile），用无界面浏览器从 `file://` 打开截图。几个人同时干活时用 `--outDir` 各用各的目录。
  - `npm run build:popup`：插件工具栏面板构建到 `extension/popup/`（文件名不带哈希，产物提交进仓库）；`--mode mock` 是面板的演示构建。
  - `npm run typecheck`：只做类型检查。`npm run affectui -- <名字>…`：从 affectUI 公开 registry 拉免费组件（付费的会返回 401，拉不到）。
- **界面检查**：维护者本机有两套 Playwright 脚本（不在仓库里），对演示构建跑：下载页 34 项、素材库 47 项（点按钮、看文字和状态、量动效时长）。
  改了界面以后先 `npx tsc --noEmit -p .`，再演示构建、跑这两套检查。
- **macOS 上要注意**：Tauri 默认会往 CSP 的 style-src 里加哈希，WebKit 看到哈希就不再认 `'unsafe-inline'`，页面里所有内联样式都会失效，
  所以 `tauri.conf.json` 里用 `dangerousDisableAssetCspModification: ["style-src"]` 关掉了这一改写。界面在 WKWebView（Safari 内核）里跑，玻璃、模糊和动效要在真窗口里看。

### 9.0 下载页的输入框（`pages/downloads/Composer.tsx`，2026-11-30 补的几处，参考 sdown）

- **分享文字**：粘贴一段文字（输入框的 `onPaste`、「+ › 粘贴剪贴板里的链接」）时只取里面的链接。规则三处一样（界面 `lib/detect.ts` 的 `pickLinks`、后端 `detect::pick_links`、插件 `sniff.js` 的 `mediaLinkIn`）：
  一整段就是一条干净的链接（没有空白、http(s):// 开头、没有中文标点）原样就是它，路径里本来有中文的不截断；否则从里面取（`extract_links`：只认 http(s)://，
  链接到第一个空白或非 ASCII 字符为止，去掉结尾的英文标点、括号配对时还回去，主机名里要有「.」，重复的只留一个），「看这个https://…」「https://…，好看」也认得出。
  输入框里已经有链接时再粘一段，接在后面、去掉重复的。一条：换成这条链接，下面写「从分享的文字里取出了链接」；
  几条：空格隔开放进去，下面写「N 个链接 · 回车全部开始下载」，回车一条一条加（`submitMany`），认不出、暂不支持的跳过并说一声，这时「只下一段」不能用；
  一个都没加上时输入框里的留着、说原因。
  后端 `Core::add` 收到带空白的文字也先取链接（插件、命令行、AI 助手原样转来的）：一条就用它，几条报「这段文字里有 N 个链接，一次给一个」。
- **选清晰度和格式…**（2026-12-30，`Streams.tsx`）：右边「保存成」菜单里的一项，输入框里是一条网页链接时能点。点开读这个链接（命令 `probe_link`，登录规则和下载一样），一行一路列清晰度、格式和编码、码率、大约多大，
  1080p 及以下最高的一档里兼容性最好的那一路标「推荐」。选好以后按钮上写「1080p60 · WebM · VP9」，只对这一条链接有效：换了链接、加完任务、在菜单里选了别的格式都回到原来的选择。
  读的结果核心库记 10 分钟，接着点下载不用再读一遍。播放列表和多视频帖子不能在这里选（先点下载，选好条目）；直链、M3U8、视频号链接时这一项是灰的。
- **素材库里已有**：输入框里是一条链接时，停 300ms 调 `library_find_url`（只查库、不联网，和插件的「下载过了」同一套规则 `ops::library::downloaded`，插件宿主的 `native_host::check` 转调的就是它：录直播、只下一段、存的网页和整站不算），
  有就写「素材库里已有 · 标题 · 打开」。照样可以回车再下一次。
- **下完那一行**：「在访达中显示」旁边一个「生成字幕」（`act.ts` 的 `canSubtitle`：进了素材库、不是图片、不是录直播），跳到 `#/library?asset=<id>&tool=subtitle`，
  素材库认 `tool=subtitle|convert|trim`，打开详情「处理」的那一页。「更多」菜单里也有。

### 9.1 剪贴板提示（`crates/captae-core/src/clipboard.rs`、`apps/desktop/src-tauri/src/clip_ask.rs`）

复制了视频链接、**而且 1 分钟内把 Captae 拿到前面（或打开 Captae）**，才问一句要不要下载：下载页在输入框上方出一张提示卡，别的页面弹提示条。
复制的那一刻什么都不弹，插件在网页上也不弹（原来两边复制了就提示，复制链接多半是要发给别人，打扰）。设置里「复制链接时问我要不要下载」关掉就都不问。

- Captae 开着时：后台线程每半秒看一眼系统剪贴板的变更次数（`NSPasteboard.changeCount`，只看次数、不读内容），记下最近一次变化的时间、那时 Captae 在不在前台（`AskGate`）。
  主窗口拿到焦点时才读一次剪贴板，是视频链接（平台视频页、媒体直链、M3U8）才问。
  App「分享」复制出来的一小段文字（「3.85 复制打开抖音，看看【某某的作品】… https://v.douyin.com/abc/ …」，500 字以内、里面正好一条链接）也算，问的是里面那条链接
  （`clipboard::is_media_link` → `detect::extract_links`，2026-11-30）。插件在网页里看到的复制同样先取出链接（`sniff.js` 的 `mediaLinkIn`，抖音网页版「分享 › 复制链接」复制的就是这种）。在 Captae 自己里面复制的（那时 Captae 在前台，登录窗口也算）不问；一次复制最多问一次。
  复制完马上切过来、后台还没看到这次变化的，拿到焦点那一刻先看一眼，算在切过来之前。
- Captae 没开时没人看剪贴板：插件在网页里看到复制了视频链接，经宿主写 `<数据目录>/copied-link.json`（链接和时间）。打开 Captae 时读走它，
  剪贴板里还是这个链接、又在 1 分钟内，就问。别的程序里复制、Captae 又没开的，不知道是什么时候复制的，不问。
- 刚打开 Captae 时，主窗口拿到焦点那一刻页面多半还没在听事件：页面挂好监听以后调 `clip_check`，由它来问这一次；之后每次拿到焦点由 `on_window_event` 来问。
- 侧栏「浏览器里发现的」只放最近 3 条视频和声音（开着很多网页时找到的东西很多，图片最多，全列出来太占地方），标题右边写「全部 N 个」，全部在「浏览器插件」页。

### 9.2 拖进窗口、复制文件（`shell/DropZone.tsx`、`src-tauri/src/drag_link.rs`、`Core::import_paths`，2026-11-30，参考 sdown）

- **拖文件进来**：本机的视频、声音、图片，或者装着它们的文件夹，拖进窗口任何地方就放进素材库。拖进来时整个窗口蒙一层浅色、中间一张玻璃卡片「松手放进素材库」；
  松手后提示条「放进素材库 N 个 · 查看」，本来就在的、不是媒体的、打不开的文件夹、到了上限各写一句；过 600ms 还没好时先出「正在放进素材库 · 第几个 / 一共几个」（后端发 `captae://import`）。
  文件留在原来的位置（素材库记它的路径，和 `import_file` 一样，不复制一份），文件被挪走时素材库写「文件已经不在了」。
  `import_paths`：
  - 文件夹往下找，按扩展名只要视频、声音、图片（`detect.rs` 的表，这次补了本机常见的 AVI、WMV、MPG、MTS、3GP、AIFF、WMA、HEIC、TIFF、BMP）。
  - 往下找时跳过「.」开头的、符号链接、macOS 的包（照片图库、Final Cut 资源库、App 这类），最多看 2 万项、往下 12 层；直接拖进来的那几项照用（符号链接跟过去，「.」开头的也要）。
  - 同一个路径已经在库里的算「已有」、不占名额；新文件一次最多 500 个（`IMPORT_MAX`），多的不放、说「一次最多放 500 个，剩下的再拖一次」（再拖同一个文件夹时前面的都是「已有」，接着放后面的）。
  - ffprobe 读不了的算跳过，打不开的文件夹单独算；没有 ffprobe 时直接报错。同一时间只跑一批（连着拖两次时第二批等第一批）。不自动转写。
  - **不自动归类**：`import_file` 会照「新下载的自动放进分类」去问 AI 模型，拖进来几百张照片就是几百次请求，还可能把照片的封面发出去；拖进来的要分类就用「用 AI 整理」。
  有弹窗开着时不接（查 `dialog[open]`：蒙层在弹窗下面，看不见）。网页版这时还要把带文件的拖动在 dragenter、dragover、drop 上都拦下（`web/Upload.tsx`）：
  不拦的话松手时浏览器会离开应用去打开那个文件。拖链接的不拦（往输入框里拖链接是正当用法）。
- **拖链接进来**：从浏览器地址栏、网页上把链接拖进来，卡片写「松手开始下载」和链接，松手等于粘贴、回车（`addJob`，跳到下载页这一条）。
  Tauri 接管了窗口的系统拖放（拖文件要它给的路径），网页自己收不到 drop，各平台拖链接时不一样（看过 wry 0.57 的源码）：
  - macOS：Tauri 照样发拖放事件、路径是空的。链接在系统的「拖放剪贴板」（`NSPasteboardNameDrag`，拖的那一刻由浏览器写进去）里，`drag_link` 读它、取出第一条 http(s) 链接。只在拖进来一个没有路径的东西时才读，不碰平常的剪贴板。
  - Linux（WebKitGTK）：链接以 `text/uri-list` 来，wry 当成一条「路径」（`https://…`）跟着事件来，页面按开头分出来。wry 把它整个做了百分号解码（`%2B`、`%26` 会变回 `+`、`&`），查询参数里带这些的链接可能变样，这种照旧粘贴。
  - Linux 上从网页里（不是地址栏）拖来的链接（2026-11-30 Devin 在 Ubuntu 上真拖发现）：没有 Tauri 的拖放事件，WebKitGTK 按默认做法直接把主窗口打开到那个网页。
    主窗口里的外部链接都是交给系统浏览器开的，会跳去别的网站的只有拖进来的链接：`drag_link::nav_guard`（一个只有 on_navigation 的 Tauri 插件）拦下主窗口去别的 http(s) 网站的跳转
    （Captae 自己的页面、asset / ipc 协议、调试版的开发服务器放行），发 `captae://drop-link` 给页面，DropZone 当成拖进来的链接下载；同一条链接 3 秒内只下一次。
    实测（隐藏的测试版，页面里 `location.href = 外部链接` 模拟）：窗口没跳走、那条链接下完进素材库、自己页面里换页照常、连着来两次只加一个（`test/b3fix_real.py`）。Linux 上真拖还要在虚拟机上再看一次。
  - Windows（WebView2）：不是文件的拖放 wry 直接拒绝，没有事件、网页也收不到。只能拖文件，链接照旧粘贴。
  - 从页面里面开始的拖动（选中一段带链接的文字拖一下）Tauri 也当成拖进窗口，macOS 上拖放剪贴板里就是那段文字：页面 `dragstart` 时记下、`dragend` 或松手时清掉，这期间的拖放不接。
- **复制文件**：素材详情「更多」里「复制文件 · 粘贴到剪辑软件或访达里」（在「在访达中显示」下面），多选工具条也有。剪贴板里放的是文件本身（clipboard-rs 的文件列表，像在访达里 ⌘C），
  文件不在了的跳过，网页、整站素材不给；命令在别的线程上做（读库、开剪贴板不卡窗口）。Linux 上 clipboard-rs 把路径直接接在 `file://` 后面、不编码，先写成编码好的地址（文件名里有 #、%、中文的也认得）。
  访达、文件资源管理器里粘贴是系统的做法；各家剪辑软件收不收粘贴来的文件没有逐个试，说明里不点名字。`CAPTAE_TEST_NO_CLIPBOARD=1` 时不写剪贴板，只把文件路径写进日志。
- **真的拖出到剪辑软件**（从素材库把文件拖到别的程序里）这次没做：Tauri 没有往外拖文件的接口，要各平台原生代码。
- 已知的、这次没管的：`library_import` 收页面传来的任意路径（页面被注入时可以借它放行别处的媒体；Tauri 松手时已经放行了拖进来的东西，单堵这一个意义不大）；
  保存位置以外的媒体各占一条放行规则，素材多了以后每次读文件都要多扫几条（Tauri 的范围是逐条比对）。
- 实测（隐藏的测试版，用页面里发 `tauri://drag-enter` / `drag-drop` / `drag-leave` 模拟系统拖放，所以走不到 Tauri 自己放行的那段；macOS 拖链接先往拖放剪贴板里写链接）：
  文件 + 文件夹、再拖一次、只放行这个文件（同文件夹里没导入的图片读不到）、macOS 拖链接、链接当路径来、页面里面拖的不算、弹窗开着、「复制文件」都过。

### 9.3 1.0 的界面骨架：播放器、剪辑、合并搜索、网页版（2026-12-03；播放器的后端见 9.4，其余的后端各块接上以后各自写）

页面骨架先于后端合进来了：桌面端的播放器和剪辑（`pages/library/player/`）、合并后的搜索（`pages/library/FrameHits.tsx`）、Captae Engine 卡（`dialogs/SettingsEngine.tsx`），
网页版（`web/`，演示构建带 `&web`；登录前的几页是 `&web=<页面>&st=<状态>`，表在 `web/first/index.tsx` 开头）。命令名和返回结构是给正式实现留的口子，演示命令在 `dev/mock-d1.ts`、`dev/mock-web.ts`。
这里只记已经定下来的行为：

- **搜索结果从哪播**：点「字幕里说到的」的一句、「画面相近的」的一张小图，都是选中那条素材、在右栏的小预览里从那一秒播（和 0.5.0 一样，方便连着看几条）；要放大再点小预览上的「放大」。
- **放大后的预览收起侧栏**：进去时侧栏自动收起，回素材库时放回进去之前的样子（本来收着的还收着）。这是临时的：`store` 里的 `bigView` 开着时 `shell/Window.tsx` 按收起画，不改记下来的 `sideOff`；
  放大期间用户自己点开侧栏只管到这一次放大结束。
- **图片也进「画面相近的」**：一张图就是一帧。后端照样一条素材一组（图片那一组只有一张、`at` 不用），界面把图片收进最后一张卡片「图片」，小图上没有时间，点了选中那张图。类型筛选是音频、网页时不搜画面。
- **时间轴把手的键盘**：段两端的把手是 `role="slider"`，Tab 走得到（走到时那一段先选上），←→ 挪一帧（`player_open` 给的 `fps`，没有按 24），按住 Shift 挪 1 秒，画面跟着端点走，不触发整页的「←→ 跳 5 秒」。
  无损时起点的规则和拖的时候一样，只落在关键帧上：挪完吸到最近的关键帧，吸回了原地就直接到这个方向上的下一个关键帧。
- **剪辑接上了真后端**（2026-12-03，后端见 6.2）。剪辑的状态在 `player/edit.ts`（剪辑方案、关键帧、导出），算法在 `player/edl.ts`；播放器自己的状态还在 `player/state.ts`，
  那里原来的 `useEdl` / `useKeyframes` / `exportEdl` 这几个已经没人用了。
  - 自动存：改了以后停手 400 毫秒存一次（`edl_set`）；换素材、离开这一页、导出之前马上存（后端按存着的那一份导出；关窗时也试着存一次）。没存上时说一次，下次改动再试。
    导出之前那一次没存上就不导出、说明是剪辑方案没有存上（照旧导的话出来的是上一次存下的旧方案，还报成功）。同时在路上的保存最多一条：
    上一次还没回来时再存，先等它回来再看要不要存，所以导出一定排在保存之后。
  - 拖时间轴上的段：一路在变的只换界面上的样子（`live`），松手才存、才算一步撤销。右边的列表晚一拍跟上（`useDeferredValue`），先顾时间轴跟手。
  - 撤销 / 重做：⌘Z / ⇧⌘Z（Windows、Linux 上是 Ctrl，Ctrl+Y 也认），只在剪辑里，管这次打开期间对剪辑方案的改动（最多 200 步，不存进素材库）；
    把手上连着按方向键（同一端、间隔不到 0.8 秒）并成一步。输入框里的 ⌘Z 不拦。
    macOS 上这两个键页面收不到 keydown，是菜单栏转过来的（9.4 的「菜单栏的撤销、重做」）。
  - 胶片条：每条时间轴一个 `lane`，换了一截马上要新的，上一次还没取的后端不再取；新的没到之前留着上一批。关键帧一般整条一次给完，多到分段给的跟着看的那一截要。
  - 导出：进度条上面写「正在导出第 k 段，共 n 段」（任务的 `step`）；点了取消、任务编号还没到（第一条进度事件在路上）时先记着，编号一到就取消。
- **Captae Engine 的版本号**跟着 Captae（`engine_parts` 的 `version` 由后端给编译时的版本；网页版里是服务器的版本），它没有自己的版本号。1.0 以前的「下载引擎」那一块（`Settings.tsx` 的 `Engines`）删了，网页版的设置也用这张卡。
- **网页版和桌面端不一样的地方**（在 `web/NOTES` 之外新定的）：
  - 下载列表里「要登录」「要验证」的任务，按钮是「去交登录状态」，打开「设置 › 已登录的网站」（服务器上没有登录窗口）。
  - 侧栏没有「AI 助手」，`#/agent` 只剩预设（1.0 不做 AI 助手连服务器）。
  - 复刻的整站没有「打开」（回放）和 AI 复刻的工程那两个按钮，定格版在新标签页打开；剪辑里「换一段声音」选的是这台设备上的文件，先上传（`web/Upload.tsx` 的 `uploadOne`，进度在右下角的上传卡里），传完自动选上。
  - 设置：「字幕 › 语音转文字」看 `server_status` 的 `whisper`，默认镜像不带，这时只有一句说明和「怎么换」（指向 `docs/DEPLOY.md` 的 `#speech-to-text`）；「帮助 › 上手清单 › 重新查看」把侧栏关掉的清单放回来。
- **网页版的事件连接**（`web/events.ts`、`web/link.ts`）：标签页看不见时断开，看得见了马上再连；看得见时连接自己断了按 1、2、5、10、30 秒重试，看不见时不重试。
  原因是没人用就休眠、按用量计费的平台（Cloudflare Containers）上，页面连着实例就一直不睡。服务器状态的一分钟轮询在看不见时也停。`events.ts` 不碰浏览器的任何东西；
  真的连接是一条 WebSocket，由 `web/bridge.ts` 的 `openEvents` 开，演示构建里是演示用的连接。页面上 `<html data-link>` 是现在的状态。
  - **每次连上（第一次也算）都重新取一遍快照**（`store.ts` 的 `resync`）：只在断过再连上时才取的话，页面 `boot` 到第一次连上之间的变化看不到，「连不上服务器」也不会自己恢复。
    取快照的那一会儿收到的事件照常处理、同时记下，快照放进状态以后再往状态里写一遍（快照可能比它们旧；只改状态，不再发给各页面）。
  - **重连以后对一遍后台任务**（`lib/reconcile.ts`）：任务状态平时只靠 `task` 事件，连接断着的那阵子里做完的任务，「做完了」那一条再也收不到，页面上会一直是「进行中」
    （转换的进度条、上传卡的转存行、语音识别的安装、字幕任务、预设试运行）。所以 `boot` 的快照带着还在跑的后台任务（`tasks`，核心库 `Core::tasks_now`），`resync` 时照它对：
    快照里有的换成快照里的；页面记着还在跑、快照里没有的算结束了，去掉（成没成不知道，不出提示）；已经结束的记录照旧留着。旧后端没有 `tasks` 时按空算。
  - **时间长的命令被代理掐断以后，跟着后台任务把结果等回来**（`web/longcall.ts`，接在 `web/bridge.ts` 的 `invoke` 和 `openEvents` 里；桌面端不经过）。
    转换、字幕、剪辑、导出、整理分类、装语音识别是一条到做完才回应的请求，期间一个字节都不发；Nginx 的 `proxy_read_timeout` 默认 60 秒，Cloudflare 的代理和 Tunnel 最多等 100 秒，
    到点回 504 / 524 或者干脆断开。服务器那头照常做完（16.2），页面却当成失败，再点一次就多一份。所以这几条命令（`install_whisper`、`task_convert`、`task_subtitle`、`task_trim`、
    `task_cut_lines`、`task_concat`、`task_export_edl`、`categorize_propose`、`categorize_rest`；表在文件里，对着 `ops/` 里用 `run_task` 的命令核过）的请求**不是服务器明确拒绝**时先不算失败。
    「不是明确拒绝」= `fetch` 抛了网络错误，或者状态码是 408 / 5xx 而且没有 `X-Captae-Code` 头（服务器自己回的失败都带这个头）。
    这时找这次调用之后开始、种类和素材对得上的后台任务，等它结束：成了拿任务的结果换成命令的返回值（要带素材编号的五条，入库在任务结束以后，按输出路径去 `library_query` 认，0.7 秒一次、最多 15 次），
    没成用它的报错。没有对得上的任务：事件连接连着、对过快照的马上照原来的报错；没连着的等下一份快照，最多 10 秒。
    `sub_check`、`engine_update`、`llm_test`、`proxy_test` 不是后台任务，没有任务可跟，被掐断了照旧报错（部署文档的反向代理一节写了把代理的超时调长）。
- 新的演示参数：`&long`（下载列表和素材库前两条换成很长的中文标题、很长的英文文件名）、`&upload=long`（上传卡里的长文件名）、`&whisper=on`（网页版：这台服务器带语音转文字）。

### 9.4 素材库的播放器（1.0，macOS 上是 libmpv）

右栏的小预览点了播放、放大后的预览、剪辑页，画面都由同一个播放器来放。macOS 上是 libmpv：什么封装和编码都放得了（MKV、WebM、AV1、HEVC 10bit、多音轨、内嵌字幕），
能逐帧、能精确跳转。Windows、Linux 这一版没有原生画面层，放大后的预览和剪辑页用系统的 `<video>` 套同一套控制条（没有换音轨、截一帧，逐帧按 30 帧每秒挪，
字幕由页面按逐句字幕画），右栏照旧是 `LegacyPreview`、多一个「放大」；网页版一直是 `<video>`。这套壳 2026-12-03 只在 Mac 的 WebKit 里强行打开冒烟过，2026-12-18 Devin 的 Windows 上测了预览、剪辑、导出（1.0 候选包）。
素材是带画面的视频、`<video>` 读出来却没有画面（`loadeddata` 时 `videoWidth` 是 0）算放不了（`engine.ts` 的 `wantPicture`）：解不了画面编码、解得了声音时浏览器不报错，
只放声音、画面一直黑着（Devin 的 Windows：没装「HEVC 视频扩展」时 WebView2 放 HEVC；Chrome for Testing 放 MPEG-4 Part 2 + AAC 一样是 0×0、不报错，`work/release-1.0/nopic/`）。
桌面端（本机文件）在播、时间却 8 秒一动不动，也算放不了（`engine.ts` 的 `STUCK_MS`）：Devin 的 Ubuntu 上缺 GStreamer 组件时 H.264 的 MP4 停在第一帧、MJPEG 的 MOV 停在 0.17 秒，不报错。
拖进度、暂停、播完、窗口看不见的时候不算；网页版不判断（网络慢时等数据是正常的）。藏着窗口的测试版里页面是「看不见」的，这一条测不出来。

**Linux 桌面端**的 `<video>` 是 WebKitGTK 经 GStreamer 放的，有两处它自己的毛病要绕开（`engine.ts` 的 `WEBKIT_GTK`，2026-12-24 在 GitHub 的 Ubuntu 22.04、WebKitGTK 2.50.4 上查的）：
- 有的 MP4（索引在末尾、几 MB 大，测试网站的 `clip.mp4` 就是）`preload="auto"` 或 `autoplay` 时一放就停在 0.17 秒，`waiting` 之后一直等不到数据，自带的 MiniBrowser 里也次次这样。
  改成 `preload="metadata"`（`MEDIA_PRELOAD`；右栏的 `LegacyPreview` 读出第一帧再调 `play()`）就不停，第一帧照样出得来。万一还是停住，`watch` 每秒往后跳千分之一秒、最多三次，还不动才算放不了。
- 停着拖进度，松手后的那一帧有时是黑的，时间是对的：`requestVideoFrameCallback` 收得到那一帧，是合成时丢了（没有显卡加速的机器上拖 24 次黑 2–10 次；逐帧走 60 次没黑过；和磨砂、动画、圆角都没关系）。
  再跳一次照样可能黑，所以停着拖完以后静音放出一帧马上停（`refreshFrame`，24 次没黑过）。画面会往后多走一两帧，位置照旧是松手的那一秒；这一下的 play、pause、timeupdate 不算用户的。

**网页版**（经 HTTP 连着自己部署的服务器，`bridge.ts` 的 `http`；1.0 第 3 阶段 D）用的是同一套 `<video>` 壳，右栏同样有「放大」，能进剪辑。和桌面端不一样的五处都在 `engine.ts`：
- 打开之前先问服务器这台浏览器放不放得了（17.5），放不了的直接是 `cant`，不去试：HEVC、AC3 在浏览器里不报错，等不到 `<video>` 的 error。
- iPhone、iPad 上的浏览器（内核都是系统的 WebKit）在用户点播放之前不取媒体数据：读到时长（`loadedmetadata`）就算准备好，点了播放 6 秒还读不出数据才算放不了；
  右栏的 `LegacyPreview` 同样不把「读到了时长、还在等人点播放」当成放不了。桌面浏览器不放宽：桌面 WebKit 上 VP9 的 WebM 正是「只读到尺寸就停住、不报错」。这一条没有在真机上看过。
- 全屏是浏览器的全屏：`setFullscreen` 对整页调 `requestFullscreen()` / `exitFullscreen()`，`fullscreenchange` 喂给 `fsSet`，`Workspace.tsx` 那套「版式和窗口分开」的做法原样用。
  浏览器全屏时 Esc 被浏览器拿走、页面收不到 keydown，靠 `fullscreenchange` → `off` 把版式换回来。浏览器不让进（没有用户操作）时版式照样是只有画面、铺满标签页。
  页面进不了全屏的浏览器（iPhone 的 Safari）让 `<video>` 自己全屏（`webkitEnterFullscreen`），它退出来时版式跟着回来；这一条没有在真机上看过。
  全屏版式下网页版自己的上传卡收起来（`web.css` 的 `:root[data-pfull] .wb-up`），退出就回来；连不上服务器时主区整个换成说明，放大后的预览已经不在了。
- 音量滑块（和 ↑ ↓）在两种浏览器里不出现、只留静音（`VOLUME_SLIDER`）：`<video>.volume` 写不进去的（iPhone、iPad 的 Safari，音量归系统的音量键），和没有悬停的（触屏：滑块平常收着，要鼠标停上去才出来）。
- 没有截一帧：那是原生播放器的命令（`player_shot`）；对象存储下 `<video>` 的地址是另一个源，画进 canvas 也读不出来。⌘Z / Ctrl+Z 是页面自己的 keydown，浏览器里收得到。

```
页面（apps/desktop/src/pages/library/player/）
  engine.ts   整个窗口一个播放器：发命令、听状态。三种后端：native（macOS，libmpv）、video（Windows / Linux，<video>）、mock（演示构建）
  state.ts    usePlayer（React 订阅）、playerSeek / playerNow（剪辑的时间轴拖动时用）
  hole.ts     把画面那一块的位置报给原生视图，给挡着它的几层底色开洞
  Player.tsx  画面 + 控制条；Mini.tsx 右栏的小预览；Workspace.tsx 放大后的那一页
后端（apps/desktop/src-tauri/src/player/）
  mod.rs      命令 player_open / player_close / player_cmd / player_rect / player_shot，状态事件 captae://player
  mac.rs      一个 mpv 实例（第一次播放时才建）、一条事件线程、和原生视图的对接
  mpv.rs      运行时加载 libmpv（dlopen），照 mpv 的头文件（ISC）自己写的绑定
  native.m    原生画面视图（Objective-C，约 450 行；另有约 250 行只在调试版里调得到的测试钩子，build.rs 用 cc 编）
核心库 crates/captae-core/src/ops/player.rs   和 Tauri、mpv 都无关的：按素材查路径、能不能放，Captae 的字幕写成外挂 SRT，轨道的叫法，截下来的一帧进素材库
```

**画面怎么嵌进窗口**（S1 验证过的路线 A；mpv 0.42 在 macOS 上把视图指针交给 `wid` 的那条路已经不能用）：
- 一个 `NSView`，自己托管一个 `CAOpenGLLayer` 子类，放在主窗口 webview 的父视图里、webview 的**下面**；mpv 经渲染接口（`mpv_render_context`，OpenGL）画进去，硬解是 VideoToolbox 零拷贝。
  结构参考 IINA（GPL-3.0）的 `ViewLayer.swift`、`VideoView.swift`、`MPVController.swift`，用 Objective-C 重写的，没有照抄代码。
  原生部分留一小块 Objective-C、没用 `objc2`：要子类化 `CAOpenGLLayer`、重写四五个方法、从 C 的回调里进来，写成 Objective-C 是 400 行直白的代码；用 `define_class!` 写要给每个方法手写签名和 `unsafe`，更长也更容易错。
- 主窗口的 webview 不画背景：窗口在 `tauri.conf.json` 里配了背景色，wry 0.57 建 webview 时自己就把 `drawsBackground` 关了，不用 `macos-private-api`，窗口也不用透明。
  **升级 wry 要再确认**：启动时核对一次（`player::init` → `mac::check_webview`），变了的话调试版断言失败、正式版记一行警告并在接原生层时自己关掉。
- 网页在画面那一块不画东西，挡着它的几层底色各开一个同样大小的圆角洞（`hole.ts` 开头列着哪几层、各自怎么让；样式在 `player.css` 的「原生画面层」）。
  body 和窗口骨架的底色就是窗口本身的背景色（`backgroundColor` = `--side`，这两个值要一起改），画面挂着时不画。鼠标全归网页（原生视图的 `hitTest:` 返回 nil）。
  磨砂（`backdrop-filter`）糊得到底下的原生画面，所以控制条、菜单压在画面上就是平常的轻玻璃。
- 图层设 sRGB（不设的话半浮点缓冲里的值被当成线性的，画面发灰，S1 实测平均偏 37 个色阶）；10bit 的片子用半浮点的颜色缓冲。
- 没有硬件加速的 OpenGL 渲染器时（虚拟机里，2026-12-18 Devin 的 macOS 虚拟机：两种像素格式都报 `kCGLBadPixelFormat`，播放器报「原生画面层没接上（错误码 -11002）」，什么都放不了）
  退到系统的软件渲染器（`kCGLRendererGenericFloatID`，Apple Software Renderer，GL 4.1），8 位颜色缓冲，日志记一句。慢、费 CPU，但放得出来；真的 Mac 上前两次就要到了，走不到这一步。
  本机验证：`work/release-1.0/softgl/` 的小程序让随包 libmpv 在软件渲染器上画（30 帧都有内容，硬解照常是 videotoolbox）；调试版的测试开关 `CAPTAE_TEST_PLAYER_SOFTGL` 直接走这一路，
  藏着窗口的测试版放一段视频：接上、在走、在画，深度 8。
- 网页量到的位置要加上标题栏那一段再给原生视图：用「webview 视图高度 − 页面的 `innerHeight`」（主窗口是 Overlay 标题栏，这一段是 0；不用 `safeAreaInsets`，它在两种标题栏下都是 32）。

**位置同步**（`hole.ts` → `player_rect`，同步命令，直接在主线程上改视图的位置）：页面每一帧量一次画面那一块，变了才发。
画面那一块不放在会滚动的容器里（滚动在另一条线程上，脚本知道得晚）：右栏详情卡在 macOS 上预览固定在上面、下面那一截自己滚（`.lib-dpin` / `.lib-dscroll`）。
- **原生层比网页快**：页面量到新位置的那一帧自己还没上屏，原生层一收到就挪了。所以分两种情况：
  - 跟着走（拖窗口边、侧栏展开收起）：量到就发，不等、不补偿。两头谁先上屏差不到一帧、定不死；故意晚 1、2 帧发试过，侧栏动画时错位的帧数是 3、4 倍。
  - 换地方、藏起来（小预览放大、从放大的回来、换素材、关掉）：**先等网页把新画面画出来（3 帧）再动原生层**，这几帧新地方垫着封面。
    不等的话老地方会空 2–7 帧（约 70 毫秒），露出窗口的底色；等 1 帧还会空 2 帧，等 2 帧就不空了，多留一帧。
- 两处原生这头的做法：① 图层大小变了不让系统在主线程上同步重画（`needsDisplayOnBoundsChange = NO`），改成在绘制队列上补画一次、补画时不等「这一帧该显示的时刻」。
  同步重画时主线程要等绘制队列手里的锁，而绘制队列可能正卡在 mpv 的等待里（30 帧每秒的片子一等 33 毫秒），改位置的调用全堵在后面，实测最长错位 0.5 秒；
  ② 视图贴着父视图的顶边（`NSViewMinYMargin`），窗口变高变矮、页面还没报新位置时它不会先上下跳（贴底边时拖窗口边最大错 8–9 点，贴顶边 5 点）。
- 量法（`work/1.0/p2/a/`，2026-12-03）：调试版把窗口背景配成洋红、画面那一块外面画一圈青色，按**窗口号**取这个窗口自己的画面（ScreenCaptureKit，不按屏幕区域），
  逐帧量圈里四条边上露出的洋红有多宽。先让原生层故意偏 3.5 点做对照，量出来正好 7 像素（2 倍屏），静止时是 0，方法有效。
- 量到的（正式的界面，窗口 1180×740，Apple M5 Max，2 倍屏；「点」= 像素 ÷ 2）：

  | 场景 | 最大错位 | 平常错多少 | 持续 |
  |---|---|---|---|
  | 静止 | 0 | | |
  | 进出放大后的预览（Esc 回右栏、再点放大，两个来回） | 0 | | 改之前整块空 2–7 帧 |
  | 侧栏展开、收起（250ms 的宽度过渡） | 5–35 点 | | 每次 1 帧，一个来回 3–7 帧 |
  | 放大后的预览，拖窗口边（一秒走约 250 点） | 5 点 | 3 点 | 断断续续，最长连着 80–120 毫秒；拖的时间里约四成有缝 |
  | 拖到窄窗口（右栏从常驻变成浮卡）再回来 | 7 点 | 2 点 | 最长连着 115 毫秒 |
  | 右栏的小预览，拖窗口边 | 13 点 | 5 点 | 拖的过程中几乎一直有（最长连着 0.6 秒），停手就对齐 |

  缝里露出来的是窗口的底色（浅灰），在画面挨着窗口移动方向的那条边上；画面本身不撕裂、不抖。右栏的小预览最明显：它贴着窗口右边走，窗口每动一步它都要挪，网页那一帧又比窗口晚。
  要再压的话有一个没做的办法：原生层四边各多出几点（mpv 的 `video-margin-ratio-*` 把画面留在原位），缝里露出来的就是黑边不是浅灰，位置的偏差本身去不掉。
- 试过、没用的：等 WebKit 把下一次页面内容交上来的那一刻再挪原生层（`_doAfterNextPresentationUpdate:`，内部接口），在 S1 的验证应用里反而更差（最长 170–370 毫秒）。

**命令和状态**：五条命令只有桌面端有，登记在 `captae-api` 的 `ELSEWHERE`（16.3）。`player_cmd` 收一条操作（暂停、跳转、逐帧、倍速、音量、静音、选字幕轨和音轨、全屏……，`mod.rs` 的 `Cmd`）。
音量、全屏、菜单转撤销都是 `player_cmd` 里的操作和 `player_open`、`player_rect` 多出来的参数，没有加新命令（命令数还是 68 + 49 = 117）。
状态由后端推（事件 `captae://player`，`Snapshot`）：播放中的位置一秒最多十次（S1 实测每帧推要占掉 WebKit 那头一个核的 4–10%），停着的时候每次变化都推。
- **跳转完成认 `playback-restart`**（状态里的 `restarts` 加一），不认位置：命令发出去不到 3 毫秒位置就变成目标值了，那时一帧都还没解。
  拖进度条的过程中按关键帧跳、一帧最多发一次，松手补一次精确跳转；本地刚跳过以后，后端这之前推来的旧位置不认（`engine.ts` 的 `hold`）。
  `<video>` 那一头（Windows、Linux、网页版）一次只发一个跳转（`seekMedia`）：正在跳的时候又来的只留最后一个，`seeked` 以后接着发，1.5 秒没等到也发。
  叠着发的话 WebKitGTK 一直在重新开始跳，画面停住或者变黑（2026-12-18 Devin 的 Linux）。
- 同一条素材已经开着时 `player_open` 不重新加载：右栏的小预览放大成整页、从整页回来，是同一个播放器换位置，接着原来的位置和播没播。
- 字幕：内嵌的和 Captae 生成的（素材库里的逐句字幕，打开时写成 `<数据目录>/work/player/<素材>-<语言>.srt` 挂上去，原文那一份默认开着）都由 mpv 画在画面里；控制条出来时把字幕往上让（`sub-pos`）。
- 截一帧：`screenshot-to-file`，不带字幕、原片的大小，PNG，放进图片的保存位置、挂在原素材下面（`ops::player::shot_path` / `shot_done`）。
- 纯音频没有原生层，只出声音，画面是页面画的波形。

**mpv 的设置**（`mac.rs` 的 `Engine::start`）：`config=no`（不读用户自己的 mpv 配置），不开终端、OSD，不听键盘鼠标和媒体键；内置脚本逐个关（`load-scripts=no` 只管用户目录里的，
内置的 stats、console 这些各有各的开关）；`keep-open=yes`（播到头停在最后一帧）；`sub-auto=no`、`audio-file-auto=no`（不去旁边的文件夹找同名文件）。
- **窗口看不见时**（被完全挡住、最小化、锁屏、显示器睡了）图层画不了：视频先停下、看得见了接着播（页面上还显示「在播」）；这段时间的帧直接收走不画，mpv 记的掉帧数另外记着、不作数。
- **播放期间不让电脑睡**（`sync_activity`，`NSProcessInfo` 的活动声明）：在放视频、窗口看得见时连显示器也不让熄（看长片没人碰电脑，不声明的话十分钟就熄屏，接着就被上一条停下）；
  在放声音时只是不让系统睡、进程不被 App Nap 降速；一暂停、播到头、关掉就撤。mpv 自己的 cocoa 部分会做这件事，我们没编那部分，所以由这里做。
  藏着窗口的测试版没有它时会被 App Nap 降速（实测位置只按 0.3–0.8 倍走、`ao=null` 一直报欠载），有了以后是 0.96–1.03 倍。
- **第一次建引擎**（`mac.rs` 的 `Mac::engine`，第一次播放时在阻塞线程上建：加载 libmpv、建 mpv、等主线程把原生层接上，最多等 10 秒）。三处时序：
  - 「同时只建一个」用单独的一把锁（`init`），不拿着读引擎的那把（`eng`）去建：主线程上的 `set_rect`、退出时的 `shutdown` 都要读 `eng`，而建的时候正等着主线程，拿着它会互相等到 10 秒超时。
  - 每次打开、关闭给一个序号（`seq`）：建引擎的那一会儿页面换了素材、关了播放器的，建好以后不再加载原来那一条，不留一个没有界面的在后台放。
    加载途中被关掉的再停一次（关的那一下 `stop` 可能到得比 `loadfile` 早）。
  - 等主线程接原生层超时以后这边会让 mpv 退出、销毁；排在主线程队列里的那一段要是之后才轮到，不再拿这个句柄去接。两头靠一把锁分先后：
    那一段拿着锁接，这边超时以后拿到锁，已经接完的照接完的结果算，还没开始的标上「不等了」。
- **退出顺序**（`RunEvent::Exit` → `player::shutdown`）：先摘掉原生视图（里面先摘更新回调、等绘制队列空、在它的 GL 上下文里释放渲染上下文），再让 mpv 退出、等事件线程收到 `SHUTDOWN` 结束，最后销毁。
  事件线程还在 `mpv_wait_event` 里时销毁会崩（S1 遇到过）。
- **找不到 libmpv**（正式版只认 `Contents/Frameworks/libmpv.2.dylib`，不去找系统里装的 mpv）：播放器整个不可用，`player_open` 回 `status: "cant"`，
  界面是「这台电脑上没法在这里播放」和「用默认程序打开」；应用照常启动，别的都不受影响。
- OpenGL 在 macOS 上弃用多年（现在架在 Metal 上，macOS 27 上运行正常），`CVDisplayLink` 从 macOS 15 起也标了弃用（替代的 `NSView.displayLink` 要 macOS 14，Captae 最低 12）。
  mpv 的渲染接口在 macOS 上只有 OpenGL 和软件渲染，IINA 也压在这上面；哪天系统真删了 OpenGL，要等 mpv 出 Metal 的渲染接口。

**音量和静音**（2026-12-03，`Player.tsx` 的 `Volume`、`engine.ts`）：
- 控制条上一颗按钮加一条滑块。按钮点一下静音 / 恢复，图标跟着换（静音或音量是 0、一半以下、其余，三种）；滑块是原生 range（和进度条一套样式，填充用近黑：蓝只给进度）。
  控制条够宽（520px 以上，容器查询）时滑块一直排在按钮右边；不够宽（右栏的小预览、竖屏的片子）时收着，鼠标停到按钮上、键盘焦点走到按钮或滑块上、正在拖的时候才出来，
  贴在按钮右边、盖在时间上面（时间同时让开），不挤别的按钮。滑块要比时间高一层：时间让开时透明度不是 1、自成一层，不抬高的话会盖住滑块把鼠标截走。
- 键盘照 mpv / IINA：`↑` `↓` 一次 5，`M` 静音；小预览里焦点在播放器里才认，放大后整页都认，进度条上的 `↑` `↓` 也是调音量；滑块上四个方向键都是一档。
  往上调顺带取消静音，往下调不取消（静着音按 `↓` 不该突然出声）。音量调到 0 再点「取消静音」回到上一次不是 0 的数。
  键盘调的时候画面上方闪一下「音量 85%」/「静音」（`.pl-osd`，`role="status"`）：全屏、在播时控制条收着，不然按了看不出有没有用。
- **记下来**：界面偏好 `playerVol`（`{v, m}`，`lib/prefs.ts`，和侧栏收没收起一个存法；拖滑块时停手 250 毫秒才写）。跟着播放器走，不跟着素材走。
  打开素材时 `player_open` 带上 `volume`、`muted`，后端在 `loadfile` 之前设给 mpv：第一次打开时 mpv 还是默认的 100，不带的话会先按 100 响一下。
  本地刚改过的 400 毫秒里，后端推回来的音量不认（拖滑块时一路在发，回来的是前几次的值，滑块会往回跳）。
- Windows、Linux 的 `<video>` 壳、纯音频、演示构建是同一套按钮和键盘（`<video>` 上直接设 `volume` / `muted`）。

**全屏**（2026-12-03，只在放大后的预览里；`Workspace.tsx`、`engine.ts` 的 `setFullscreen`、`hole.ts` 的 `fill`）：
- 进：控制条上的按钮、`F`、双击画面。出：`Esc`、再按 `F`、再双击、按钮；退出以后还在放大后的预览里，再按一次 `Esc` 才回素材库。只有视频能全屏。
  按钮的悬停提示开着时，提示会把第一下 `Esc` 拿去关自己；只有提示开着、没有菜单和弹层时，放大页抢在它前面处理（`Workspace.tsx`，捕获阶段）。菜单、快捷键小抄、对话框开着时照旧先关它们。
  剪辑时也能进（剪到一半想放大看一眼，不该先切回「预览」），全屏时只是看：`I` `O`、撤销重做、小抄都不响应，退出以后段都还在。带修饰键的 `F` 不算（`⌃⌘F` 是系统的）。
- 两件事分开管：这一页的**版式**（`<html data-pfull>`，样式在 `player.css` 的「全屏」）和**窗口**是不是全屏。macOS 用系统的全屏（`set_fullscreen`，窗口进全屏空间），不是自己把窗口铺满。
  窗口的状态由后端告诉页面（事件 `captae://player-fs`：`off` / `entering` / `on` / `exiting`，native.m 听窗口的四个全屏通知）：进出不一定是页面发起的
  （绿色按钮、菜单「进入全屏幕」、调度中心），系统的过渡也要半秒多。
  进：版式马上换，同时让窗口进全屏。出：先让窗口退出，等它退完（听到 `off`）版式才换回来（2.5 秒没等到也换）。
  窗口本来就全屏着（用户自己点的绿色按钮）时只换版式，退出时窗口照旧全屏；全屏期间窗口被别的办法退出了，版式跟着换回来。
- 版式：侧栏、顶栏、时间轴、右边一栏都不显示（没卸掉：逐句列表滚到哪、时间轴放大到哪，退出还在），画面那一块铺满窗口，四周是黑的
  （普通窗口里「不垫黑底」只管窗口里）。控制条最宽 860px、摆在底边正中，没有「缩回去」。
- 控制条：全屏时鼠标一直在窗口里，「鼠标在画面上就显示」不管用，改成看它动没动：2.5 秒没动、在播、没有菜单开着，控制条和鼠标指针一起藏（键盘焦点还在控制条里也藏：点过全屏按钮以后焦点就一直在它上面，原来因此不收）；
  动一下、按一下键就回来；鼠标停在控制条上不藏；暂停着不藏。WebKit 在版式变了以后会补发位置没变的移动事件，那种不算动（比屏幕坐标）。
- **原生层钉在整个窗口上**：全屏时画面那一块带 `data-fill`，`player_rect` 带 `fill`，native.m 把视图设成父视图那么大、跟着窗口自己变大小（autoresizing），黑边由 mpv 画。
  不钉的话，窗口大小由系统在改的时候位置要等网页量了再报，每一步都晚一拍（就是上面表里「拖窗口边」的那条缝）。钉住以后和网页无关。
  网页这头：`body`、窗口骨架、主区面板在画面挂着时本来就不画底，整个窗口里只有控制条。
  - **什么时候钉**（2026-12-04 带时间的日志加逐帧取画面定下来的）：系统进全屏的顺序是 `willEnter` → 约 4 毫秒后把窗口的内容区变成全屏那么大 → 放过渡动画（0.6–1.1 秒）→
    把窗口亮出来 → `didEnter`。页面按了 F 以后发的「钉满」带 `wait`，原生那头等到「系统已经开始进全屏、内容区也已经变了大小」才钉（这条请求一般比内容区变大小晚到 2 毫秒，那就是马上钉；
    还没开始的等内容区变大小、`didEnter`、2 秒，哪个先到算哪个）。两头都试过、都不行：一按 F 就钉，窗口还是原来大小、还看得见的时候原生层先变大了，旧版式的洞里露出来的是放大了一圈的画面；
    等到 `didEnter` 才钉，系统把窗口亮出来比 `didEnter` 早 50–360 毫秒（机器越忙越早），这段时间整个窗口里只有老地方的一小块画面。窗口本来就全屏着（只换版式）时马上钉。
  - **什么时候放开**：出全屏时版式要等窗口退完才换，所以系统的过渡期间原生层一直钉着。版式换回来的那一下，原生层先留着，等网页把普通版式画出来（3 帧）再缩回画面那一块
    （反过来的话网页还是全屏版式、整个窗口都不画底的那几帧里原生层已经缩回去了，四周露出窗口的底色）。代价是这 2–4 帧（30–60 毫秒）洞里的画面大小不对：
    先是钉着的那一层露出一部分，缩回去的头一帧是旧内容拉伸的。
  - **钉着时窗口的底色换成黑的**（放开时换回来）：钉着的时候网页在整个窗口里都不画底，哪一帧原生层没盖住，露出来的就是窗口的底色。系统退出全屏的过渡一开头先把内容区缩回去、
    窗口还是全屏那么大，这一下有时被取到（前后量过的 9 趟里 3 趟，1–2 帧）：露黑看不出来，露浅灰是闪一下。页面在放开之前先发一次 `bg: false`，趁整个窗口还被原生层盖着把底色换回去，
    不然普通版式画出来到原生层缩回去的那几帧，主区面板四周一圈是黑的。
  量到的数见本节末尾的「全屏的位置同步」。
- Windows、Linux：`set_fullscreen` 是窗口铺满屏幕，没有过渡，做完直接发 `on` / `off`；画面是页面里的 `<video>`，没有原生层要对。真机上还没看。

**菜单栏的撤销、重做**（2026-12-03 在真窗口里查出来的；`menu.rs`、`mod.rs` 的 `menu_undo`、`engine.ts` 的 `claimUndoKeys`）：
- 查出来的：macOS 上剪辑页收不到 `⌘Z` 的 keydown，标了两段按 `⌘Z` 段数不变。主窗口的 webview 是按「子 webview」建的（Tauri 开了 `unstable` 特性：登录窗口要一个窗口放两块 webview），
  wry 0.57 对子 webview 把 `performKeyEquivalent:` 一律答「不要」（`wry_web_view.rs`，tauri#9426 的权宜之计，注释里自己写着「这样 ⌘ 键就到不了 JavaScript」），
  带 ⌘ 的按键于是先到菜单栏；菜单里有「撤销 ⌘Z」，它拿走了。菜单栏里没有的 ⌘ 键（比如 `⌘K`）不受影响，照普通按键到页面。
- 改法：菜单里「撤销」「重做」两项不用系统预设的，换成自己的菜单项（快捷键照旧）。点了或者按了快捷键：页面说过这两个键归它（进剪辑时 `player_cmd` 的 `undoKeys`）、
  主窗口又是键窗口，就发事件 `captae://player-undo` 给页面；别的时候照系统的老办法把 `undo:` / `redo:` 发给第一响应者（输入框、登录窗口里的 `⌘Z` 和以前一样）。
  页面收到以后：输入框里有焦点、弹窗开着时撤销文字（`execCommand`），全屏时不响应，其余撤销剪辑。Windows、Linux 没有这层菜单，照旧是 keydown。
- 少了一样：没东西可撤销时这两项不会变灰（系统预设的会）。
- **升级 wry / Tauri 要再看**：哪天 wry 不再对子 webview 拦这个了，页面会同时收到 keydown 和菜单转来的事件，一次按键撤销两步。到时候把页面 keydown 里 macOS 那一支去掉，或者菜单这头不再转。

**全屏的位置同步**（2026-12-04 量的，`work/1.0/p2/f/tools/fs-sync.sh`）：量法和上面位置同步那张表是同一套（调试版窗口底色配成洋红，按窗口号取这个窗口自己的画面，逐帧数露出的洋红），
多一个测试开关 `CAPTAE_TEST_PLAYER_KEEP_BG` 让钉着时窗口底色照旧留着洋红。普通版式的帧看画面那一块外面那圈青色里四条边上的缝，全屏版式的帧整个窗口里露出一点洋红都算。
- 对照：原生层故意偏 3.5 点，普通版式里量出左、上各 7 像素（2 倍屏），每一帧都是；全屏停稳以后把原生层四边各缩 3.5 点，量出 14 像素。不做手脚时都是 0。
- 量到的（窗口 1180×740 → 全屏 1728×1084，内建屏 2 倍带刘海，Apple M5 Max；当时别的任务在跑，一分钟负载 14–25；取画面每秒 50–80 帧）：

  | 怎么进出 | 进全屏（系统过渡 0.6–1.1 秒） | 全屏停稳 | 出全屏（系统过渡 0.05–1.1 秒） |
  |---|---|---|---|
  | F 进、Esc 出 | 0 | 0 | 0 |
  | 点按钮 | 0 | 0 | 0 |
  | 双击 | 0 | 0 | 0 |
  | F 进、Esc 出（底色照正式的换成黑） | 0 | 0 | 0 |

  「0」是窗口换大小前后那一秒里取到的帧（16–83 帧）没有一帧露出洋红。对照那一趟出全屏时有 1 帧整个窗口露底（约 20 毫秒），就是上面说的「系统先把内容区缩回去」，正式版里露出来的是黑的。
- 量不到的：系统放过渡动画的那半秒到一秒，按窗口取到的画面是冻住的（最后交上去的那一帧），屏幕上实际放的是系统拿窗口快照做的缩放。那段时间屏幕上什么样只能用眼睛看，
  这里没有截整块屏幕（上面有别的应用的东西）。
- 刘海屏：系统的全屏空间把窗口放在刘海下面（内容区 1728×1084，上面 33 点是系统自己的黑条），画面不会伸到刘海两边。多块屏幕没条件看。

**已知的**：关键帧很稀的 MPEG-TS（实测的样片 12 秒里只有两个关键帧），**精确**跳转以后画面那一路解不出帧（mpv 日志里是 h264 缺参考帧），位置报的是声音的；
这时逐帧前进位置不动、后退一步走 0.2 秒，播放和跳转本身正常。同一个文件从头逐帧、按关键帧跳了以后逐帧都正好一帧；Homebrew 的 libmpv 也一样，是 FFmpeg 的 TS 解封装跳转不准那头的事。关键帧间隔 1 秒的 TS 正常。

### 9.5 外观：跟随系统、浅色、深色（`lib/theme.ts`、`src-tauri/src/theme.rs`，2026-12-29）

颜色和写法的规矩在 `docs/design/README.md` 第 2 节「深色」，这里写怎么接上的。

- **页面**：`lib/theme.ts` 把 `<html>` 的 `data-theme` 设成 `light` 或 `dark`，theme.css 按它换一套变量；affectUI 组件自己也认这个属性。跟随系统时听 `prefers-color-scheme` 的变化。
  换的那一下给 `<html>` 加 60 毫秒的 `data-theme-snap`，关掉所有过渡，不然各处颜色按各自的时长变，看着是花的。
  theme.css 没用 `light-dark()` 和 `color-mix()`：macOS 12.3 的 WKWebView 不认。
- **存在哪**：桌面端是 `settings.json` 的 `theme`（`light` / `dark`，空的是跟随系统，老设置文件没有这一项也是跟随系统）。网页版每个浏览器自己记（localStorage），不写进服务器的设置。
  插件的三个页面没有开关，跟着系统。
- **窗口**：页面以外的由 `theme.rs` 管。建主窗口以前先读设置，把窗口的外观和背景色写进配置，打开时不会先闪一下白的；跟随系统时只写背景色，macOS 读 `AppleInterfaceStyle`、Windows 读注册表的 `AppsUseLightTheme`，Linux 等窗口建好再画；在设置里改了，标题栏、系统菜单、选文件的面板跟着换；跟随系统时系统换了，背景色跟着页面走（页面每次定下外观都调 `theme_shown`；macOS 上 tao 的 `ThemeChanged` 会漏、会发旧的，不用它）。
  主窗口的背景色要等于 `--side`：macOS 上播放器的画面挂着时页面不画底（9.4），露出来的就是它；全屏放着时底色临时是黑的，这时换外观只记下新的颜色，出全屏再换上（`cap_player_set_saved_bg`）。登录窗口的底色和外观也从这里来，里面的网站看到的 `prefers-color-scheme` 跟着 Captae。
- **第一次画**：`index.html` 和插件的三个 html 里有一小段内联样式，系统是深色时先铺深色，脚本跑起来以后由 `data-theme` 接手。
  网页版可能选了和系统相反的，构建时另外在 `<head>` 最前面放一个很小的 `assets/theme-boot-*.js`（`vite.web.config.ts`；服务器的内容安全策略不许内联脚本），画第一笔之前就把 `data-theme` 定好。
- **演示构建**：默认浅色（截图和以前一样），加 `&theme=dark` 看深色，`&theme=system` 跟着系统。

### 9.6 每次下载都问存到哪（`src-tauri/src/ask_dir.rs`，2026-12-31，微信群里提的）

设置 › 下载 ›「每次下载都问我存到哪」（`askDir`），默认关。开了以后，在 Captae 里或者浏览器里点下载，先弹系统的文件夹窗口，选好才开始。

- **任务先加进列表、停着等**（`Job.ask_dir`，状态是 `pause`），核心库发 `Event::AskDir`，桌面端收到再弹窗口，选好了调 `Core::set_job_dir`。
  不在 `add` 里等着用户选：插件经宿主加任务最多等 30 秒，窗口可能开着好几分钟。选的文件夹写进任务自己的 `req.output_dir`（以前只有命令行和 AI 助手会带），重试、重开以后还存到那里；多视频帖子挑出来的几条跟着它，不再问。
- **谁会问**：来源是 `ui`、`extension`、`clipboard` 的，而且没带保存位置。订阅、AI 助手、手机、分享链接加的不问，电脑前面可能没有人。
  命令行和服务器没有窗口：只有桌面端启动时调了 `set_asks_dir(true)`，别的程序读到这个设置也照常下。
- **一次只开一个窗口**：0.3 秒内连着加进来的（一次粘几条链接、插件「全部下载」）问一次，存到同一个文件夹；窗口开着时又来的，关了再一起问。
- **点取消**：刚加的就是不下了，和浏览器的「另存为」一样。没选就退出 Captae 的，重开以后还停在列表里，那一行写「还没选保存位置」，点「选位置」再选；这时点取消，任务还留着。「继续」「马上开始」对这种任务也是再问一次。
- 窗口从上次选的文件夹打开（`askDirLast`），那个文件夹不在了就用保存位置。Captae 藏着、最小化时先把主窗口拿出来，文件夹窗口挂在它上面，不会被浏览器挡住。
- 单独选过文件夹的任务失败了（没有写入权限、盘满了），「换保存位置」只换它自己的（`choose_job_dir`），不改总的保存位置。
- 网页版没有这一项，文件只能存在数据卷里（17.5）。

## 10. 动效

规矩和数值在 `docs/MOTION.md`（代码注释里的「配方 a」「配方 c5」指它的小节）。数值来自 Emil Kowalski《Animations on the Web》课程的曲线和时长，加上对几款参考应用录屏的逐帧实测；
仓库里只写我们自己的取值和理由，课程的练习和演示代码不进仓库。React 根上 `<MotionConfig reducedMotion="user">`，系统开了「减少动态效果」时每一处都只淡入淡出。

## 11. 测试和调试

- `cargo test -p captae-core`：单元测试 + 端到端（本机有 ffmpeg、aria2c、yt-dlp 时真的跑下载、合并、入库、转换、剪辑、拼接、换音轨、字幕、预设）。
  `cargo test -p captae-desktop`：命令白名单、登录窗口的地址和导航规则、旧地址的路由。
  `cargo test -p captae-api`：后端接口（第 16 节）的 70 条命令每条至少调一次、入口权限表、`/files` 的越界路径、`/events`；本机有 ffmpeg 时转换、剪辑这些真的跑。
  搜画面（6.3）要真模型的测试（分词和预处理对着 Python 的输出、平均向量、改存外部数据、S2 测试集的命中率、模型自检；**按精度各有一份**：fp32、fp16 的各平台都执行，
  int8 的「和 Python 接近」「平均向量」「命中率」只在 macOS 上有，macOS 以外另有一条看着「int8 过不了自检」）在没设 `CAPTAE_TEST_VISION_MODELS=<放着 S2 模型的目录>` 时跳过并打印一行（跳过的测试照样算通过，所以验收和真机上另设 `CAPTAE_TEST_VISION_REQUIRE=1`：找不到模型就失败。2026-12-03 Linux 容器里一次「7 条都过」其实一条都没执行，就是这样看错的）；
  队列、下载（本机假服务）、两道门、抽帧规则不用模型。Linux 上另设 `CAPTAE_ORT_DYLIB=<libonnxruntime.so 的路径>`。
  `cargo test -p captae-remote`：给手机的局域网服务（配对、白名单、Range 下载、事件、只读的分类和逐句字幕；1.0 第 4 阶段的能力清单、剪辑方案、时间轴、按方案导出和取消、能不能放和换封装、只下一段）。
  `cargo test -p captae-mobile`：手机端的绑定。里面有一条 `nothing_new_is_sent_to_an_old_computer`：电脑没报能力时 1.0 的每一条都不发请求（第 18 节）。
  `node --test scripts/test-extension.mjs`：插件里不碰真网页也能测的部分（站点模块认帖子的规则、av 号换算、字幕语言代码；连服务器那一块的去向、哪些状态码算连不上、
  状态只看记着的、`settings` 消息收哪些键、令牌只在保险箱里，用假的 IndexedDB），不用装任何包。真网站的 DOM 在测试浏览器和 Aside 里看。
  内网地址、socks 代理不联网也测得了（`net::testkit`）：只听回环的小网站（记每一次访问、认 Range、带 `?to=` 的回跳转）、会记账的 SOCKS5 代理（可以要用户名密码，
  自带一张「域名 → 地址」的表，测试里的假域名只有它认得，直连根本连不上）。本机的假服务都在回环上，要测「外网地址跳转到内网」「域名解析到内网」得有外网的替身：
  测试用的域名表 `net::test_dns`（只在测试和调试版里编译）给名字指定地址，并能标成「当成外网」。调试版另读 `CAPTAE_TEST_DNS=pub.test=127.0.0.1!,evil.test=127.0.0.1`（结尾的 `!` 是当成外网）。
  CI（`.github/workflows/ci.yml`）：macOS 和 Ubuntu 22.04 上各跑一遍核心库和命令行的测试，`cargo deny check`（配置和逐条豁免的理由在 `deny.toml`）、`npm audit --omit=dev`，插件的语法检查和测试。
  `node --test apps/desktop/src/pages/library/player/edl.test.mjs`：按字幕改剪辑方案的换算（和核心库用同一组例子，6.2）、撤销重做，不用装任何包。
  `node --test apps/desktop/src/web/events.test.mjs`：网页版事件连接的开合（标签页看不见时断开、看得见再连、重试的间隔，见 9.3），不用装任何包（Node 22.18 以上能直接读 .ts）。
  同一种写法的另外两个：`apps/desktop/src/web/longcall.test.mjs`（长命令被代理掐断以后跟着任务等结果）、`apps/desktop/src/lib/reconcile.test.mjs`（重连以后对后台任务），都见 9.3。
  `node --test apps/desktop/src/lib/fileName.test.mjs`：设置里文件名的例子和核心库算的一样（4.1）；`partTitle.test.mjs`：分 P 的标题怎么拆。
  `apps/ios/scripts/test-logic.sh`：iOS 上不用模拟器就能测的纯逻辑（存到手机的起名、扫码页的再认规矩，第 18 节），和 `test-ink.sh` 同一种做法。
- **测试数据目录**：设 `CAPTAE_HOME=<目录>` 后所有数据放在这个目录下（`data/`、`Movies/`、`Music/`、`Pictures/`），测试版的登录存储也和正式版分开；
  这时桌面端不注册插件宿主（不然会把浏览器里的插件指到测试版上），要测插件时另设 `CAPTAE_REGISTER_HOST=1`。测试数据目录的 `data/settings.json` 写 `"autoUpdate": false`，免得每次都去下新版引擎。
- **开发版要换一个标识编译**：`TAURI_CONFIG='{"identifier":"app.captae.dev"}' cargo build -p captae-desktop`，再 `CAPTAE_HOME=<目录> target/debug/captae-desktop` 运行。
  原因：标识和正式版一样时，单实例插件会把新启动的这个直接交给正在运行的 Captae（测的其实是正式版），WebKit 的数据目录、登录存储也会和正式版共用。几个人同时测时各用各的标识。
  不设 `CAPTAE_HOME` 不要运行任何桌面端（会读写正式版的数据、改浏览器里插件宿主的登记）。
- **只在调试版里有的开关和钩子**（`cfg(debug_assertions)`，正式版不编译这些代码）：
  - `CAPTAE_TEST_ONTOP`：主窗口和登录窗口浮在最上面、被挡住也照常画。台前调度开着时，从终端启动的窗口抢不到前台、会被收进侧边条，WebKit 也不画。
    **别人正用着电脑时不要开**：窗口一旦被显示出来就盖在最上面。
  - `CAPTAE_TEST_NO_SHOW`：插件、命令行要求打开窗口时（「在 Captae 里查看」「打开 Captae」、打开某条素材）只让页面跳过去，不把窗口拿到前面；
    登录窗口照常建好、照常打开网页，只是不显示（测关窗以后网页停没停：打开一个本机测试页，不静音地播一段全是零的音频、每秒向本机服务器报到，关窗后数还报到几次）。
  - `CAPTAE_TEST_NO_CLIPBOARD`：不写系统剪贴板（「发给 AI」、复制文字改成记一行日志）。实测「发给 AI」一律先打开它。
  - `CAPTAE_TEST_NO_BROWSER`：「在浏览器里登录」（5.2）不真的去打开浏览器；过渡页的地址（带令牌）记在 `login-test` 那一类日志里（`handoff-url …`，只有调试版记），
    实测脚本拿它在测试浏览器里开，免得系统拉起别的浏览器。
  - `CAPTAE_TEST_CLIPBOARD=<文件>`：用这个文件代替系统剪贴板（剪贴板提示、「粘贴」读它；改一次文件算复制一次），实测剪贴板提示不碰用户的剪贴板。
    `CAPTAE_TEST_CLIP_SECS=<秒>`：把剪贴板提示的「1 分钟内」改短。`<数据目录>/clip-test.json` 写 `{"focus": true}` / `{"focus": false}`：当作主窗口拿到 / 失去焦点（藏着的测试版拿不到真焦点）。
  - 播放器（9.4）：`CAPTAE_LIBMPV=<路径>` 指定加载哪一份 libmpv（不设时调试版依次找安装包里的、`apps/desktop/src-tauri/binaries/libmpv/`）；
    `CAPTAE_TEST_PLAYER_BG`：窗口看不见时也照常播（藏着的测试版永远「看不见」，不设它视频一播就被停下）；`CAPTAE_TEST_PLAYER_AO=null`：声音输出换成空的，不出声；
    `CAPTAE_TEST_NO_ACTIVATE`：窗口显示出来但不激活应用、台前调度下不被收进侧边条（要看画面的验证用：窗口配置里另写位置、`"focus": false`、标题写明是验证用）；
    `CAPTAE_TEST_PLAYER_OFFSET=<点>`：原生画面层故意偏这么多（量位置同步时做对照）。
    `player_cmd` 另有几个只在调试版里管用的操作：`info`（mpv 版本、硬解、掉帧数、原生视图在哪）、`hit`（某个点上最上面的原生视图是哪个类）、
    `testWindow`（一步步改主窗口大小）、`testMini`（最小化 / 放回来）、`testMouse`（合成鼠标按下、抬起、移动、按着拖动，直接交给 webview，不动真鼠标）、
    `testKey`（往测试窗口自己发一次按键，不动真键盘：带 ⌘ 的照 AppKit 的顺序先问 webview、再问菜单栏，验「快捷键有没有被菜单抢走」用；`menu: true` 是直接点菜单栏里那个快捷键的项）、
    `testWin`（窗口是不是全屏、在不在当前的桌面上、多大，菜单项发过几次动作、最近一次按键走到了哪一步）。
    `CAPTAE_TEST_FAKE_FULLSCREEN`：播放器的全屏不真的动窗口，只把状态照系统的顺序走一遍（藏着窗口的测试版用：藏着的窗口一进全屏就会被系统显示出来、占掉一整块屏幕）。
    `CAPTAE_TEST_PLAYER_KEEP_BG`：全屏时原生层钉着也不把窗口底色换成黑的（量全屏的位置同步时窗口底色是洋红，要留着才数得出露没露）。
    要看画面的验证还要留意两件事（2026-12-04 碰到的）：用户在别的应用的全屏空间里时，测试窗口不在当前桌面上，WebKit 不画、量出来的都不作数（先看窗口的 `onActiveSpace`、页面的 `document.hidden`）；
    窗口不激活时 WebKit 不给页面悬停（`:hover` 不变，合成的鼠标移动也一样），`:focus-visible` 也不认（`document.activeElement` 照常跟着 Tab 走），按下、拖动、抬起照常。
    `testMouse`、`hit`、`testWindow`、`testMini` 挂在播放器的引擎上，播放器从没开过时什么都不做、也不报错：要用之前先开一次播放器。
    前端构建时 `VITE_PLAYER_BACKEND=video npm run build`：在 Mac 上强行用 Windows、Linux 的 `<video>` 版播放器壳（`player/engine.ts`），不设就按系统定。
    藏着的窗口里要注意两件事：网页的过渡动画不走（控制条收没收起看 `pointer-events`，别看透明度；换素材时旧的详情卡不退场），页面没在播放时脚本会被系统挂起到下一次 `eval.js`。
  - `<数据目录>/eval.js`：写进去的 JS 会在主窗口里执行一次（自动化走查界面用；结果用 `invoke('js_log', …)` 写进日志再读）。
  - `<数据目录>/login-test.json`：登录窗口的测试钩子（在网站那块或工具条里执行 JS、让网站那块跳到某个网址、往存储里放假的登录 cookie、列出 cookie 名字、改窗口大小、关窗……）。
    `{"pageRead": "网址", "secs": 8}` 让看不见的读取网页（4.8）打开一个网址、等满几秒，测它出不出声、读完停没停。
  - `CAPTAE_TEST_DOUYIN_ORIGIN=http://127.0.0.1:端口`：抖音的 light 页、签名脚本、详情接口、爬虫页都改到本机的测试服务上（4.8，只认 127.0.0.1），不等那 1.5 秒。
    `{"paint": true}` 只让 WebKit 不管窗口被不被挡住都照常画；**不要写 `{"top": true}`**，它会先藏再显示主窗口、浮在最上面。
- **在别人正用着的电脑上实测**（测试版的窗口要是浮到屏幕上，会被当成自己的 Captae 来用）：
  - 测试版放进自己的 .app 外壳（标识和编译时的一样），Info.plist 写 `LSUIElement`（不进程序坞，用户看不到也点不到）；入口脚本里设 `CAPTAE_HOME`、`CAPTAE_TEST_NO_SHOW`、`CAPTAE_TEST_NO_CLIPBOARD`，不设 `CAPTAE_TEST_ONTOP`。
    宿主在桌面端没开时会用 `open -a` 拉起这个外壳，那样启动拿不到调用方的环境变量，所以这些都写在入口脚本里。
  - 编译时让主窗口一开始就是隐藏的：`TAURI_CONFIG` 里除了标识，再把 `app.windows` 整个写一遍并加上 `"visible": false`（数组是整个替换的）。
    Tauri 先按配置建窗口（默认可见）、再跑我们的 setup，`--background` 要到 setup 最后才把窗口藏起来，中间会显示一下。正式版不受影响（macOS 上宿主拉起 Captae 用 `open -g -a`，本来就要显示窗口）。
  - 一律带 `--background` 启动（`open -n -g <外壳> --args --background`），核对一律用 `eval.js` 读页面、读日志和文件。窗口从没显示过时页面是「隐藏」状态：定时器会被限流，
    网格里 `loading="lazy"` 的缩略图不会加载，要核对图片和媒体能不能读，用 `new Image()`、`<video>` 直接按 asset 协议读。
  - 停测试版用 `osascript -e 'tell application id "<标识>" to quit'` 正常退出，停完 `pgrep -f <测试数据目录>` 确认没有残留。不要用 `kill -9`（退出流程一步都不走，yt-dlp、ffmpeg、aria2c 会留成孤儿）。
  - 重新装外壳时先把整个 .app 删掉再建：原地覆盖已经签过名的文件，内核还记着旧的签名，启动时会被当成「签名无效」直接结束。
  - 窗口从没显示过时 WebKit 会把页面的脚本挂起：耗时长、中间又不发事件的命令（比如订阅时读整个频道的 `sub_add`），回复会一直卡到下一次有事件或 `eval.js` 把页面叫醒。
    这类命令结束前发一个事件（`sub_add` 结束前发 `subs`），实测脚本也别把「回复慢」当成命令卡住。
- **退出**：⌘Q、托盘菜单里的「退出 Captae」、关主窗口（选了退出的，14.9）、收到 SIGTERM（`kill`、关机）/ SIGHUP（启动它的终端关了）/ SIGINT（终端里 Ctrl-C）都走同一个退出流程（`RunEvent::Exit`）：删 `control.json`、
  结束还在跑的 yt-dlp、ffmpeg、aria2c 连同子进程；录直播的原始数据留着，下次打开整理好。收到信号 5 秒还没退完、或者又来一个信号，就自己做完这两件事直接退出（`main.rs` 的 `quit_on_signals`）。
- 命令行：`captae probe <链接> [--json]`、`captae download <链接> [--sample <MB>] [--items 1,2|all] [--record-live [--max-minutes N]] [--json]`、`captae update [--force] [--json]`、
  `<链接>` 也可以是用引号括起来的一整段分享文案，从里面取第一条链接（和桌面端输入框同一个规则，`detect::pick_links`）。
  `captae engine [--health] [--json]`、`captae status`。`probe` 和 `--sample` 在本进程里跑、不经过桌面端；`--json` 输出一行。退出码 0 成功、1 失败、2 用法不对、3 播放列表要选条目。
  样片默认放在 `<数据目录>/samples/`。几百个网站的批量实测就是用 `--sample` 跑的。录直播的 Ctrl-C 见 4.6。
- 插件宿主的排查日志：`CAPTAE_LOG=captae_core::native_host=debug` 每条消息记用了多久；超过 3 秒的、连不上要重新打开 Captae 的，info 级别就会记。

## 12. 打包

```
scripts/build-release.sh         打正式安装包（给这台 Mac 的那种芯片）：依次运行下面几步，编译时去掉本机路径
scripts/release-macos-intel.sh   发版时打 Intel 版：取 GitHub 的 Intel 机器上编好的 Captae.app，交给 build-release.sh --prebuilt 签名、公证、做 dmg（见下面）
scripts/fetch-sidecars.sh        准备附带的 yt-dlp（目录版）、deno、ffmpeg / ffprobe、aria2c（从源码编）、libmpv（从源码编）、captae；已经有的跳过，下载的都要校验
cd apps/desktop/src-tauri && cargo tauri build --config tauri.release.conf.json --bundles app
scripts/sign-macos.sh            钥匙串里有 Developer ID 证书时：整个 app 重签、签完自检，然后交给 Apple 公证、钉上结果（见下面）
dmgbuild -s apps/desktop/src-tauri/dmg/settings.py …   把 Captae.app 做成 dmg（窗口的背景图、大小、图标位置；装在 target/dmgbuild-venv）；有证书时 dmg 也签名、公证、钉上
scripts/check-bundle.sh          检查打好的 dmg（只读挂载，不运行桌面端；附带程序在看不到 Homebrew 的环境里跑；程序里有本机主目录的路径也算不过；第 8 项核对安装包窗口）
scripts/render-dmg-background.sh 改了安装包窗口的背景页或 layout.json 以后重新截背景图（两张 PNG 提交进仓库）
python3 scripts/gen-licenses.py  依赖变了以后重新生成 licenses/rust-crates.md、npm-packages.md
```

**安装包窗口**（在访达里打开 dmg 看到的那一页）：不用 Tauri 自带的 dmg 脚本（它靠 AppleScript 让访达排版，要有人看着屏幕、不能锁屏，排出来也只是默认的白窗口），
用 dmgbuild（MIT，Python 3.11 以上；版本和校验值写死在 `src-tauri/dmg/requirements.txt`）直接写 `.DS_Store`，没人看着也能打，每次一样。
- 版式：标题「Drag Captae to Applications」和一句副标题在上面（安装包窗口只能有一种语言，用英文）；一条五格的开放电影剧照「胶片」横穿窗口，从一块轻玻璃（和界面里浮在内容上的玻璃同一套变量）后面经过，
  玻璃外面清楚、里面糊开；Captae 和「Applications」两个图标、中间的箭头在玻璃上。背景页源码 `apps/desktop/src/dmg-background/`（React，和界面同一套 theme.css、Hugeicons），
  `scripts/render-dmg-background.sh` 用无界面 Chrome 按 1 倍、2 倍各截一张，dmgbuild 合成带高清版的 TIFF。窗口大小、图标位置、玻璃的位置都在 `src-tauri/dmg/layout.json`，背景页和 `settings.py` 读同一份。
- `.DS_Store` 里的窗口大小是**连标题栏一起算**的（macOS 26 的访达实测：写 660×400，内容区只有 660×368，背景图下面被切掉 32 点），
  所以写进去的高度是内容区加 `titleBar`（32），背景图也多画这一截底色（标题栏矮的旧系统上露出来的是同色）。
- 窗口有背景图时，访达在深色模式下也按浅色画图标的名字（深色字），所以背景只做浅色这一版。指向「应用程序」文件夹的快捷方式叫 Applications，和标题一致。

`tauri.release.conf.json` 把附带程序（`externalBin`）、插件文件夹、`licenses/`、`THIRD_PARTY_NOTICES.md` 打进安装包，并且给整个 app 做本地签名：`bundle.macOS` 里
`"signingIdentity": "-"`、`"hardenedRuntime": false`。没有 Apple 的开发者证书时，不封好整个 app 的签名（只有链接器给主程序加的临时签名、Info.plist 和资源没封），
从网上下载后打开很可能被说成「已损坏」；hardened runtime 只在公证时有用，本地签名时开着它，yt-dlp 加载不了自己带的 Python 库（没有 Team ID，过不了库校验），deno 也会因为没有 JIT 授权跑不了 JS。

**两种芯片各一个包**（`_aarch64`、`_x64`，不出二合一的 universal：附带程序各带两份，安装包要大一倍）。附带程序都在同一种芯片的机器上准备，不交叉编译（aria2、libmpv 是从源码编的）：
- Apple 芯片的在维护者的 Mac 上编。Intel 的在 GitHub 的 Intel 机器上编（`release-winlinux.yml` 的 `macos-intel`，公开仓库不收费），跑的是同一个 `build-release.sh`，只做本地签名，
  `check-bundle.sh` 也在那台 Intel 机器上跑一遍；编出来的 Captae.app 只留作那次运行的产物，不挂到 Release。
- 证书、公证凭据、更新签名的私钥不放到 GitHub 上：维护者用 `scripts/release-macos-intel.sh <标签>` 取回来，和日志里的提交号、SHA256 对照，再从签名那一步往下做。Apple 芯片的 Mac 上签完自检、检查要跑 Intel 的附带程序，得装 Rosetta。
- Intel 版和 Apple 芯片版的差别：没有搜画面（6.3）；重新编码用不了 VideoToolbox（第 6 节，退回 libx264）；「更准的对时间」装 `numpy<2`、torch 停在 2.2.2，只用 CPU（`music/align.rs`、`captae_align.py`）。
  2026-12-28 在 GitHub 的 Intel 机器（macOS 15、Python 3.12）上试过：语音识别和「更准的对时间」的组件都装得上，人声分离、精确对齐、转文字都出了对的结果（3 秒的一句话，分离和对齐各二十几秒，大半是加载模型）。

**libmpv**（播放器用，9.4）：Homebrew 的现成包最低要 macOS 27、只有 arm64，还带着 50 个互相用 `/opt/homebrew` 绝对路径引用的动态库（62.5 MB），不能用。
`fetch-sidecars.sh` 的 `build_libmpv` 从官方源码包编（mpv 0.42.0、FFmpeg 9.1 的库、libass、FreeType、FriBidi、HarfBuzz、dav1d、libplacebo；meson、ninja 这些工具装进缓存目录里自己的 venv，不动 Homebrew）：
- 依赖全部编成静态库链进**一个** `libmpv.2.dylib`（约 20 MB），它只动态依赖系统自带的库和框架，所以没有「库之间的路径改成相对的」这回事，只把它自己的名字改成 `@rpath/libmpv.2.dylib`。
- 只留播放要的：FFmpeg 不带编码器（除了截一帧用的 PNG）、封装器、网络、设备，没开 `--enable-gpl` / nonfree；mpv 不带命令行播放器、脚本、Vulkan、它自己的 cocoa 部分。
  对 mpv 的构建脚本有三小段改动（原因和内容在脚本的注释和 `licenses/libmpv/SOURCE.md` 里），换 mpv 版本时要重看。
- 放在 `binaries/libmpv/libmpv.2.dylib`，`tauri.release.conf.json` 的 `bundle.macOS.frameworks` 把它放进 `Contents/Frameworks`；主程序按「自己旁边的 `../Frameworks/`」找它，不靠 rpath。
- `sign-macos.sh` 签 Frameworks 里的库（在附带程序之前），自检时编一个小程序（`scripts/mpvload.c`）用同一个证书、hardened runtime 签了去加载它（库校验）；
  `check-bundle.sh` 第 2 项：它在不在、只依赖系统的库、加载路径里没有 `/opt/homebrew` 和 `/usr/local`、最低系统不高于 `MACOS_MIN`、在看不到 Homebrew 的环境里真的加载一次；第 5 项查主目录路径，第 7 项查 `licenses/libmpv/`。

**Developer ID 签名和公证**：钥匙串里有「Developer ID Application」证书时，`build-release.sh` 在 Tauri 本地签完以后用 `scripts/sign-macos.sh` 由里到外整个重签，
都开 hardened runtime、带时间戳：
- yt-dlp 目录版带的 `Python.framework`：官方 zip 打包时把符号链接展开成了完整的副本（`Versions/Current`、framework 顶层的 `Python` 和 `Resources`，还有 framework 外面的 `_internal/Python`），
  codesign 认不出这是什么 bundle（bundle format is ambiguous），签不了。先恢复成 PyInstaller 原来的符号链接（只换内容和版本目录里一模一样的），再整个当 framework 签。
- Resources 里其余的 Mach-O 一个个签（yt-dlp 的引导程序和 .so），然后 MacOS 里的附带程序，最后整个 app。
- 同一个团队签的库能过库校验（yt-dlp 的 Python 库都能加载；aria2c 的依赖都静态链在里面）；deno 带 `src-tauri/entitlements/deno.plist`（JIT），没有它开着 hardened runtime 跑不了 JS（实测一跑 JS 就崩）；
  yt-dlp 不用额外授权（实测 `--version`、`--list-impersonate-targets`、模拟 Chrome 读网址都正常）。
- 签完自检：在 hardened runtime 下、用 `sandbox-exec` 挡住 `/opt/homebrew` 和 `/usr/local`（模拟没装 Homebrew 的 Mac），把附带程序都跑一遍，有一个跑不了就停下，不交给 Apple。

签完先把 app 打成 zip 交给 Apple 公证、钉进 app，做好 dmg 以后 dmg 也签名、公证、钉上（刚公证完偶尔钉不上，会等 30 秒重试），
下载的人打开时系统只问一句「是从互联网下载的，要打开吗」。Apple 的公证记录存在 `target/release/notary/<文件名>.log.json`（过了也可能有提醒）。
公证用 App Store Connect API 密钥（`~/.appstoreconnect/private_keys/AuthKey_*.p8` 加 Issuer ID），Issuer ID 这些写进 `keys/notary.env`（`keys/` 不进仓库），变量名见 `build-release.sh` 开头。
`check-bundle.sh` 第 3 项核对：每个程序和库是同一个团队签的、可执行文件开着 hardened runtime、带时间戳、app 和 dmg 上都钉着公证结果、Gatekeeper 对 app 和 dmg 都认（Notarized Developer ID）。
**打包用的脚本跑在 macOS 自带的 bash 3.2 上**：字符串里变量后面紧跟中文时要写成 `${变量}`，不然 bash 会把中文的字节当成变量名的一部分（`set -u` 下直接退出）。
版本号在 `Cargo.toml` 的 `[workspace.package]`（命令行、MCP 报的版本也是它）、`tauri.conf.json`（安装包和 Info.plist）、`apps/desktop/package.json`、`extension/manifest.json` 四处，一起改。
附带程序的版本写在 `fetch-sidecars.sh` 里，
yt-dlp、deno 的版本另记在 `binaries/*.version`，改了版本号就重新下；yt-dlp 先用官方公钥验 `SHA2-256SUMS.sig`（装了 gpg 时）再核对 SHA256，deno 核对脚本里写死的 SHA256 和官方 `.sha256sum`。

## 13. 多语言

界面、提示、命令行输出支持 8 种语言：简体中文（原文）、English、繁體中文、日本語、한국어、Deutsch、Español、Français。
写法、词表、术语和检查脚本（`scripts/i18n.py`）见 `docs/I18N.md`，这里只记和架构有关的几件事。

- 三处各有一个小模块，写法相同（代码里写中文原文，按原文查译文）：核心库 `crates/captae-core/src/i18n.rs`（`tr!`，词表编译时放进程序）、
  界面 `apps/desktop/src/i18n/`（`t()`，词表按语言分块加载，插件工具栏面板只打进 `common`、`popup` 两个分册）、插件 `extension/lib/i18n.js`（`tr()`）。
- 设置里的 `language`（空 = 跟随系统）由桌面端、命令行、MCP、插件宿主共用；跟随系统时按系统首选语言里第一个支持的，一个都不支持时用英文。
  启动快照带 `systemLang`、`lang`；插件宿主的 `hello` 回复带 `lang`、`langSet`，插件跟 Captae 实际用的语言（插件里显示的错误说法、任务记录是 Captae 生成的），
  电脑上没有 Captae 时跟浏览器。插件在 `chrome://extensions` 里的简介按浏览器语言（`extension/_locales/`）。
- 后端生成的文字（任务记录、错误说法、通知、`fmt`、文件夹名）按生成那一刻的语言写，换语言以后已经生成的不变。
  界面、插件判断情况一律看固定字段，不看文字：`fail.code`、`fail.reason`、`fail.brief`、`job.untitled`（标题还是读取前的占位）、`job.probeAt`（这一次读取从什么时候开始）、
  固定代码的错误（`errors::coded`，比如「停止并保存」时任务已经不在录制的 `NOT_RECORDING`；经本机控制接口、插件宿主转发时带着 `code`）。
- 给 AI 看的固定说明只用英文：MCP 的 `instructions`、工具和参数的说明、错误里的 `next`、`skills/captae/SKILL.md`。工具的显示名字（MCP 的 `title`）跟界面语言；
  命令行打印给人看的「下一步」用 `ErrorCode::cli_hint`，跟界面语言。
- 存下来的值不翻：预设的步骤（`presets.rs` 按中文解析，显示时用 `step_label` / `stepLabel` 翻）、协议值（「保持原格式」「最高可用」）、站点名和素材的来源（存中文原文，显示时翻）。
  字幕翻译的目标语言跟界面语言（简体中文照旧传「中文」）。
- 换语言时界面整个按新语言重新挂一次（`main.tsx` 的 `Root`）。这一次挂载不播进场动画：Motion 的动画直接到终点，刚开始的 CSS 动画在画出来之前跳到结尾；
  设置弹窗还开着，焦点留在语言那一栏。macOS 菜单栏跟着重建（`src-tauri/src/menu.rs`）。
- 只能有一种语言的地方用英文：安装包窗口（标题、Applications 快捷方式）、打包配置的 `shortDescription`。`src-tauri/Info.plist` 的 `CFBundleLocalizations` 列出 8 种语言，
  系统的文件选择窗口、文本框右键菜单用对的语言，「系统设置 › 通用 › 语言与地区 › 应用程序」里也能单独给 Captae 选语言（Captae 选「跟随系统」时跟着它）。
- 字体按 `lang` 换中日韩的字形（`theme.css`、插件的 `ui.css`）：同一个汉字简体、繁体、日文写法不同。


## 14. Windows 和 Linux

2026-11-24 起有 Windows 10/11 x64 和 Linux x86_64（Ubuntu 22.04 及以上、Debian 12、Fedora 39 这一档）版，功能和 macOS 版一样。
ARM 的 Windows、Linux 没有安装包（代码能编，附带程序没准备）。下面只记和 macOS 不一样的地方。

### 14.1 位置

| | macOS | Windows | Linux |
|---|---|---|---|
| 数据目录 | `~/Library/Application Support/app.Captae.Captae` | `%LOCALAPPDATA%\Captae\data`（不放漫游的 `%APPDATA%`：引擎、语音模型几百 MB 起） | `$XDG_DATA_HOME/captae`（`~/.local/share/captae`） |
| 保存位置 | 影片 / 音乐 / 图片 › Captae | 视频 / 音乐 / 图片 › Captae | XDG 用户目录（没设退回 `~/Videos`） |
| 安装位置 | `/Applications/Captae.app` | `%LOCALAPPDATA%\Captae`（NSIS，装给当前用户，不要管理员） | deb：`/usr/bin/captae-desktop` + `/usr/lib/Captae/`；AppImage 单个文件 |
| 附带程序 | `Contents/MacOS/` + `Contents/Resources/yt-dlp/` | 安装目录（和 captae-desktop.exe 同一层）+ `yt-dlp\` | `/usr/lib/Captae/`（平铺，`tools::sidecar_dir_of`） |
| ONNX Runtime（搜画面，6.3） | 静态链接在程序里 | `lib\onnxruntime.dll` | `/usr/lib/Captae/libonnxruntime.so.<版本>` |

Linux 的附带程序不放 `/usr/bin`：会和系统的 ffmpeg、aria2c 冲突，dpkg 拒装（`scripts/build-release-linux.sh` 的说明）。
桌面端、命令行、找插件宿主都用 `tools::sidecar_dir_of`：`<exe 目录>/../lib/Captae/captae` 在就用那里，不然用 exe 所在的目录。

### 14.2 进程（`tools.rs`，接 4.7）

- Windows：每个外部工具起来后放进自己的 Job Object（`KILL_ON_JOB_CLOSE`）。`kill_tree` 先结束整个 Job，再按进程快照找漏掉的子孙（比创建时间，防进程号复用）；
  Captae 崩了、被任务管理器结束时系统关掉句柄，工具也跟着结束。`alive` 用 `OpenProcess` + `GetExitCodeProcess`。
- 「停止并保存」在 Windows 上发 **Ctrl-C**（不是 Ctrl-Break：yt-dlp 里的 Python 收到 Ctrl-Break 直接退出，不收尾；aria2c 只认 Ctrl-C）。
  外部工具带 `CREATE_NO_WINDOW` 起，各有一个看不见的控制台，Ctrl-C 只能从连着这个控制台的进程发，所以交给一次性的辅助进程 `captae __ctrl-c <pid>`
  （命令行的隐藏子命令：连上那个控制台、发一次、退出），不在 Captae 自己的进程里换控制台。找不到 captae.exe 或发不出去时，马上结束进程树、整理录到的部分（原来的兜底）。
- 根证书：Linux 上按发行版找系统证书包设 `SSL_CERT_FILE`（附带的 ffmpeg、aria2c 用的 OpenSSL 编译时写的 `/etc/ssl`，Debian 系上没有 `cert.pem`）；
  Windows 不设（ffmpeg 用 schannel、aria2c 用 WinTLS，读系统证书库）。
- `which`：Linux 补 `~/.local/bin`、`/usr/local/bin`（从应用菜单打开时 PATH 里常没有）。不经过 `Toolbox::command` 起的程序也加 `no_window`，Windows 上不闪黑窗。
- 命令行在 Windows 上接 Ctrl-C、Ctrl-Break、关控制台、注销、关机（`tokio::signal::windows`），行为和 unix 的信号一样（录直播第一次 Ctrl-C 停止并保存、第二次直接退出）。

### 14.3 插件宿主（`native_host.rs`，接第 8 节）

- Windows：清单写在数据目录 `app.captae.bridge.json`，注册表 `HKCU\Software\{Google\Chrome,Chromium,Microsoft\Edge}\NativeMessagingHosts\app.captae.bridge` 的默认值指向它（用 winreg 写，`status()` 读回来核对）。
  Chrome 各渠道只读 Chrome 的键；Chromium、Brave、Vivaldi、Opera、Arc 先读 Chromium 的、再读 Chrome 的；Edge 先读自己的、再读这两个（Chromium 源码 `launch_context_win.cc`、微软文档）。
  清单直接指向 `captae.exe`（浏览器直接启动它，第一个参数是 `chrome-extension://…/`，命令行据此当成 `native-host`）；只有便携模式（设了 `CAPTAE_HOME`）写 .bat。
- Linux：各浏览器的 `~/.config/<浏览器>/NativeMessagingHosts/`，含 Beta / Dev 渠道；Flatpak 版浏览器写在 `~/.var/app/<id>/config/…`，清单指向沙盒里看得到的包装脚本
  （`flatpak-spawn --host`），要用户自己跑一次「浏览器插件」页给出的 `flatpak override --user --talk-name=org.freedesktop.Flatpak <id>`（放宽浏览器沙盒，Captae 不替用户开）；Snap 版 Chromium 照样写，多半连不上。
- AppImage：运行时挂在 `/tmp/.mount_xxx/`，退出就没了，清单不能指过去。AppImage 版启动时把 `captae` 拷到数据目录 `host/` 再登记（`ext_cmds.rs`）；
  宿主拉起桌面端用 `app_path` 里记的 .AppImage 文件（`$APPIMAGE`）。这份宿主在桌面端没开时自己读视频信息，用的是自动更新下载的 yt-dlp（附带的它够不着）。
- 认是哪家浏览器拉起的：Linux 读 `/proc/<父进程>/exe`，Windows 用进程快照 + `QueryFullProcessImageNameW`，按表里各浏览器程序路径的末尾几段比对。
- 桌面端在 Linux 上一启动就去掉值为 `disabled:` 的 `DBUS_SESSION_BUS_ADDRESS`（Chrome 给插件宿主设的，单实例插件连会话总线时会 panic），宿主拉起时也不传下去。
- 拉起桌面端：Windows 带 `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`，Linux `setsid`，浏览器关掉插件时桌面端不跟着结束。
  被拉起的桌面端的报错输出写进数据目录的 `launch.log`（每次覆盖，没设 `CAPTAE_LOG` 时按 info），宿主里有个线程等它、退出了收走。

### 14.4 网络和更新

- 系统代理（接 4.4）：Windows 读 `HKCU\…\Internet Settings`（`ProxyServer` 两种写法、`ProxyOverride`、`AutoConfigURL` 当 PAC 按直连）；
  Linux 先环境变量，再读 KDE 的 `kioslaverc` 或 GNOME 的 gsettings。
- yt-dlp 一律带 `--encoding utf-8`：它往管道打印时按 stdout 的编码 `encode(…, 'ignore')`，Windows 上全角的「？」「：」「｜」会被丢掉，
  打印出的最终路径和磁盘上的文件名对不上（PyInstaller 打包的 yt-dlp 不认下面这些环境变量）。
- 起 Python 程序（yt-dlp、语音识别脚本、pip）一律设 `PYTHONIOENCODING=utf-8`、`PYTHONUTF8=1`、`PYTHONUNBUFFERED=1`（`tools::python_utf8`）：
  Windows 上不设时按 ANSI 代码页往管道写，yt-dlp 打印的最终路径里全角的「？」「：」对不上磁盘上的文件。
- 语音识别安装：建环境时优先用 3.12、3.13、3.11、3.10（Windows 用 `py -3.12` 这样选，Linux 找 `python3.12`），都没有才用默认的 Python；
  组件没有这个 Python 的 wheel 时删掉这个环境，提示装 Python 3.12。建好虚拟环境先升级 pip（Ubuntu 22.04 的 venv 里是 pip 22，不认 `--progress-bar raw`，升不了就不报进度），只装现成的 wheel（`--only-binary :all:`，
  Python 太新、没有对应 wheel 时直接说要装 Python 3.12，不去编源码）。
- yt-dlp 自动更新（接 4.3）：三个平台都开，用官方目录版 `yt-dlp_win.zip` / `yt-dlp_linux.zip`；验签、SHA256、自检、退回一样。
  macOS 用 ditto 解压（保留签名要的符号链接和扩展属性），Windows、Linux 用 Rust 的 zip 包（挡 `../`，符号链接只许指向包里面）。
  Windows 上某个版本的 yt-dlp 正在跑时，那个目录挪不动、删不掉：挪不动报更新失败、继续用原来的，删不掉的下次再删。
- 读取信息时 yt-dlp 读浏览器的登录状态失败（Windows 上 Chrome / Edge 的 app-bound 加密、浏览器开着锁住了数据库，Linux 上密钥环没解锁）：
  任务记录里说明原因，这次不带浏览器的登录状态再读一次（`queue.rs`，`login::browser_failure_hint`）。设置里能选的浏览器按系统分：Safari 只在 macOS；Windows 上 Firefox 排第一，其余写明读不了。

### 14.5 登录窗口（接 5.1）

- 窗口在 Windows / Linux 上保留系统标题栏（`titlebar_height` 是 0）。网站那块用单独的数据目录 `<数据目录>/login-store`：
  Windows 上 wry 给每块 webview 建自己的 WebView2 environment，目录不同就是不同的浏览器进程；Linux 上 Tauri 按目录分 `WebContext`，cookie 是这个目录下的明文 `cookies` 文件，目录设成 700。
- 读、删 cookie 直接调 `ICoreWebView2CookieManager`（`login_win.rs`）、`WebKitCookieManager`（`login_linux.rs`），带点的域名（`.youtube.com`）也删得掉。
  登录窗口没开时建一个看不见的窗口 `login-store` 来读（同一个数据目录，什么命令都不能调），闲 2 分钟关掉。
- 拦截：Linux 用 WebKitGTK 的 `UserContentFilterStore`，和 macOS 同一份规则；Windows 在网站那块把 wry 挂的 `asset.` / `ipc.` / `tauri.` WebResourceRequested 过滤器摘掉
  （自己加过滤器回 403 不行：wry 的处理函数先拿到请求、回的内容会盖掉自己的）。命令白名单本来就不分平台。
- User-Agent：Windows 用 WebView2 自己的（和 Edge 的写法一样），下载时 `--impersonate chrome:windows`；Linux 照 macOS 装成 Safari。

### 14.6 桌面端外壳和界面（接第 9 节）

- 主窗口一开始就无边框、先藏着（`tauri.windows.conf.json`、`tauri.linux.conf.json` 覆盖 `app.windows`；Tauri 合并配置时数组整个替换，打包配置不要再覆盖 `app.windows`），
  按屏幕缩好再显示，`--background` 时不显示。
- 界面最上面一条标题条（`shell/WindowControls.tsx`）：右边最小化、最大化 / 还原、关闭，Windows 照 Windows 11（46×32、关闭悬停红底），Linux 照 GNOME（浅灰圆钮）；
  整条能拖，双击最大化。做不到的：Windows 11 悬停最大化按钮出贴靠布局（WebView2 盖满客户区，系统收不到 `WM_NCHITTEST`；Win+Z 照常能用）、
  标题条右键的系统菜单（Alt+Space 能出）、模态弹窗开着时标题条点不到；Linux 固定三个按钮在右边，不读 GNOME 的 `button-layout`。
- 说法按系统换（`lib/os.ts`）：文件资源管理器 / 文件管理器、回收站、Ctrl+K、开始菜单 / 应用列表；快捷键在 Windows / Linux 只认 Ctrl。演示后端加 `&os=win`、`&os=linux` 看两种样子。
- 剪贴板提示（接 9.1）：Windows 看 `GetClipboardSequenceNumber`，「Captae 在不在前台」不靠窗口的焦点事件（焦点在 WebView2 子窗口里，点回 Captae 时 tao 不发 `Focused(true)`），
  改成每半秒看 `GetForegroundWindow` 是不是主窗口、登录窗口；Linux 用 X11 XFixes 的剪贴板事件计数（不读内容），连不上 X11（纯 Wayland）时只在窗口拿到 / 失去焦点时各读一次。
- 退出：Windows 关机、注销时 tao 会让主窗口走正常的关闭流程，和关窗口一样收拾；调试版从控制台跑时接住 Ctrl-C、关控制台。Linux 的 SIGTERM / SIGHUP / SIGINT 和 macOS 一样。
- 关主窗口时留在后台还是退出、托盘图标：见 14.9。Linux 上玻璃的底色调实了一些，WebKitGTK 画不出模糊时字也不被下面的内容干扰。
- 菜单和弹层都走 `lib/topLayer.ts` 的 `openLayer`：WebKitGTK 2.52 里，写在带 `backdrop-filter` 的元素（输入框）里的弹层进了顶层还按原来的位置画，会跑到窗口左上角、点不着，要关开一次 `display` 才按窗口算。
- 打开浏览器的扩展程序页面（`open_browser.rs`）：按浏览器的程序路径起它、带 `chrome://extensions`；没装那个浏览器时复制地址。Linux 在文件管理器里显示失败时退回打开所在文件夹。

### 14.7 打包（接第 12 节）

- Windows：`scripts/build-release-windows.ps1`（PowerShell 5.1 也能跑；三个 ps1 存成带 BOM 的 UTF-8）→ `fetch-sidecars-windows.ps1`（yt-dlp 目录版验签、deno、BtbN 的 GPL ffmpeg 9.0.2、aria2 官方 1.37.0，校验值写死）
  → `cargo tauri build --bundles nsis` → `check-bundle-windows.ps1`。NSIS：当前用户、WebView2 缺了静默下载、中英文；
  搜画面用的 `onnxruntime.dll`（官方 1.32.0，取自 PyPI 的 wheel，wheel 和 DLL 的校验值都写死）放 `binaries\windows\lib\`，作为 resources 进安装目录的 `lib\`；
  它依赖微软 VC++ 运行库，安装程序不带，检查脚本试着加载它、缺运行库时提醒（这几处改动 2026-12-03 只在 Mac 上过了语法解析，没在 Windows 上执行过）。
  安装钩子 `src-tauri/windows/installer-hooks.nsh`：装和卸之前结束安装目录里的附带程序（浏览器拉起的 captae.exe 不是桌面端的子进程；`stop-helpers.ps1`，
  安装程序是 32 位的，要运行 Sysnative 下的 64 位 PowerShell、进程列表从 WMI 取，32 位的 PowerShell 读不到 64 位进程的路径），装的时候再把旧的 captae.exe 挪开
  （结束以后到写新文件之间浏览器可能又拉起宿主），卸载删三个注册表键，勾了「删除应用程序数据」再删数据目录。
  `stop-helpers.ps1` 不结束运行它的安装程序、卸载程序自己（从自己往上找的进程，加上名字是 `uninstall.exe`、`Au_.exe` 的）：手动运行新版安装程序、选「先卸载旧版」时，
  新版原地运行旧版的 `uninstall.exe _?=安装目录`，原来连它也结束了，安装程序报「Unable to uninstall!」（0.5.0 发版前 Devin Windows U3）。0.4.0 及以前的卸载程序里还是旧脚本，
  所以从这些版本手动升级时还会碰上（改选「不卸载」直接装就好，应用内更新不走卸载），从 0.5.0 往后不会。
  `captae.exe` 自己的版本资源（文件属性里的版本号）由 `crates/captae-cli/build.rs` 写（tauri-winres，和桌面端同一套），桌面端的由 tauri-build 写。
  安装程序不签名（2026-11-24 定：这一版是测试版），第一次打开会被 SmartScreen 拦，点「仍要运行」。
- Linux：`scripts/build-release-linux.sh`（在 Ubuntu 22.04 上，glibc 2.35）→ deb 和 AppImage → `check-bundle-linux.sh`。aria2 官方没有 Linux 版，脚本从源码静态编（OpenSSL 3.5、c-ares、zlib、Expat、SQLite）；
  ffmpeg 用 BtbN 的静态版。搜画面用的 `libonnxruntime.so.1.32.0`（官方，取自 PyPI 的 wheel，x86_64 和 aarch64 的校验值都写死）放 `binaries/linux/lib/`，
  deb 里作为 resources 平铺进 `/usr/lib/Captae/`，AppImage 里和别的附带程序一样后放（不经过 linuxdeploy，文件原样）；deb 的依赖写明 `libstdc++6`；
  检查脚本核对它在、只有一个、校验值对、加载得了、版本对、要的 glibc 不超过 2.35（换版本时两个 Tauri 配置里的文件名要跟着改）。
  素材库里播放靠 WebKitGTK 经 GStreamer 解码：deb 依赖 `gstreamer1.0-plugins-good`、`gstreamer1.0-libav`，推荐 `gstreamer1.0-plugins-bad`
  （Ubuntu 默认不装 libav，H.264 / AAC 播不了；`-bad` 里有 H.264 / HEVC 的解析器，2026-12 在一台 Ubuntu 22.04 上没有它时视频卡在第一帧，装上才播），
  **deb 的「依赖」不能比上一版多**：应用内更新是 `pkexec dpkg -i`，不会去装缺的包。1.0.0 刚发布时把 `-bad` 写进了依赖，从 0.5.0 应用内更新就失败（包留在「没配置好」的状态），
  2026-12-27 改成「推荐」：用 `apt`、软件中心手动装时照样一起装上，应用内更新时缺它也装得上（有的电脑上素材库里 H.264 会卡在第一帧，手动 `sudo apt install gstreamer1.0-plugins-bad` 就好）。检查脚本会查有没有多出来的依赖。
  托盘图标用的 `libayatana-appindicator3-1` 也是「推荐」：开了 `tray-icon`，`cargo tauri` 会自己把它写进「依赖」，打包脚本再去掉；从老版本应用内更新上来、又没装它的，
  关窗口时按没有托盘处理（14.9）。AppImage 自己带着这个库和它要的几个。
  AppImage 打开 `bundleMediaFramework` 带上打包机器上的 GStreamer 插件（随带哪些看打包机器装了什么，清单要在打包机器上重新生成）。
  `-bad` 不装在打包机器上（会整包拷进去，连带几十个用不着的库），打包脚本单独下载它、只取 `libgstvideoparsersbad.so` 和它要的 `libgstcodecparsers` 放进 AppImage。
  WebKitGTK 放不了 asset 协议给的视频（一律 FormatError），素材库详情里的 `<video>`、`<audio>` 在 Linux 上改用桌面端起的本机小服务
  （`media_server.rs`：只听 127.0.0.1、地址带每次启动随机的令牌、只给 asset 协议放行范围里页面要过的文件、支持 Range），
  `tauri.linux.conf.json` 的 CSP 为它在 `media-src` 里加了 `http://127.0.0.1:*`（改主配置的 CSP 时这里要跟着改）。AppImage 分两步打：先让 Tauri / linuxdeploy 打不带附带程序的（linuxdeploy 处理不了 yt-dlp 目录版里的库），再解开、放进附带程序、用原来的 runtime 重新拼。
  AppImage 随带的系统库清单在 `licenses/linux-appimage-libs.md`，换了打包机器的系统或 Tauri 版本要在 Ubuntu 22.04 上跑 `scripts/gen-appimage-libs.sh` 重新生成
  （0.3.0 升 Tauri 2.12 时忘了，打包检查第 7 项没过；脚本找库属于哪个包时不算打包机上装着的 Captae 自己的 deb）。
  随带哪些看打包机器上装了什么，发版的包在 GitHub 的机器上打、和本机打的不一样（0.2.0 的 Release 包带 libwayland-client.so.0，Devin 那台打的不带、多 5 个 GIO 模块），
  所以把本机新打的和上一版 Release 上的 AppImage 一起给脚本，列两边的并集（`gen-appimage-libs.sh local.AppImage v<上一版>.AppImage`）。
- 两边都和 macOS 一样去掉本机路径（`--remap-path-prefix`；Windows 另加 `/PDBALTPATH:%_PDB%`）。
- 许可证（`licenses/`）：aria2 在链接 OpenSSL 3 的 macOS、Linux 构建上按 GPL-3.0-or-later 分发（OpenSSL 3 是 Apache-2.0，和 GPLv2 不兼容），Windows 构建用 WinTLS 按 GPLv2+。
  `scripts/gen-licenses.py` 按三个平台汇总 Rust 依赖（「平台」一列），跑之前要 `cargo fetch --locked`。

### 14.8 测试

- 本机：Windows 用 `cargo check --target x86_64-pc-windows-gnu`（mingw）只查编译；Linux 用 Docker 里的 Ubuntu 22.04 跑测试（arm64 也行）。
  单元测试的假程序：unix 是 sh 脚本，Windows 是 `.cmd` 调同名 `.ps1`（`tools::testkit`）。录直播那几组、几个假 yt-dlp 写成大段 sh 的测试只在 unix 跑；Windows 的 Ctrl-C 送达由 `interrupt_lets_tool_finish` 测（要先 `cargo build -p captae-cli`）。
- 真机：在 Devin 的 Windows Server 2022、Ubuntu 22.04 虚拟机上打包、安装、逐项实测（脚本和记录只在维护者本机 `work/winlinux/`）。不在别人正用着的电脑上起测试版（第 11 节）的规矩一样适用。

### 14.9 关窗口时留在后台、托盘（`tray.rs`、`shell/CloseAsk.tsx`，GitHub issue #13，2026-12-31）

- 点主窗口的关闭（窗口按钮、Alt+F4、⌘W、任务栏里的关闭）看设置 `onClose`：空 = 先问（默认，老用户升级上来也是），`background` 留在后台，`quit` 退出（1.1.0 以前的样子）。
  在「设置 › 通用 › 关闭窗口时」改；弹窗里的「以后都这样，不再问」默认勾着，选完就存进 `onClose`。
- 留在后台：主窗口藏起来，下载、订阅、录直播、插件和 MCP 的本机接口照常。藏之前发 `window_hidden`，页面把正在放的停下（播放器是 `engine.ts` 的 `pause`，Windows、Linux 右栏的小预览是 `Detail.tsx` 的 `LegacyPreview`；还在打开的也不再自己放起来）：不停的话 `<video>` 会接着出声。
- 问的时候后端发 `close_ask`，页面弹窗，选完调 `close_choice`。页面卡住、弹窗出不来时也关得掉：问出来 1 秒以后再关一次就退出（1 秒以内算连点，不理）。
- 托盘图标（Windows、Linux）：选了留在后台时一直在；没选的话只在窗口藏着时在，包括插件用 `--background` 拉起来的那种。左键打开窗口（Linux 上点哪个键都出菜单，由桌面定），
  菜单两项：打开 Captae、退出 Captae。窗口藏没藏自己记（`HIDDEN`），不问窗口：Linux 上刚调完 `show` 就问，问到的还是旧的。
- macOS 不放菜单栏图标：图标还在程序坞里，点它发 `RunEvent::Reopen`，窗口就回来。全屏时先退出全屏、等动画走完再藏，不然那块全屏空间会留下一片黑。
- Linux 的桌面不一定有托盘：先看装没装 appindicator 的库（`libappindicator-sys` 找不到库会 panic），再看会话总线上有没有 `org.kde.StatusNotifierWatcher`，
  没有的话看 X11 的老式托盘（`_NET_SYSTEM_TRAY_S0`，库自己会退回它）。都没有（没装扩展的 GNOME）时不藏，改成最小化，弹窗里的说法也跟着换。
- 更新：留在后台的人很少真的退出，「退出时装上」不太会轮到，靠侧栏和设置里的「重新打开」。

## 15. Captae 自己的更新（`apps/desktop/src-tauri/src/app_update.rs`）

2026-11-28 加，0.3.0 起有（0.2.0 没有这个功能，0.2.0 的用户要手动下载一次新版）。Captae Engine 里 yt-dlp 的每日更新是另一回事，见 4.3。
手机端不在这里：iOS 走 App Store，Android 的 APK 版发布时另做。

### 15.1 做法

- 用 Tauri 官方的更新插件 tauri-plugin-updater（2.14）：minisign 验签、macOS 原子地换掉整个 .app（失败时放回旧版）、没有写权限时弹系统的管理员密码框、
  Windows 运行 NSIS 安装程序、AppImage 换文件、deb 用 `pkexec dpkg -i`。它要 tauri 2.12 以上，2026-11-28 跟着把 tauri 从 2.11 升到 2.12（wry 0.57；
  Windows 上直接调 WebView2 的 `webview2-com` 跟着到 0.39、`windows-core` 到 0.62，前端 `@tauri-apps/api` 到 2.12）。
  打包要 tauri-cli 2.12 以上（给更新包签名的 `signer sign --app-version` 是 2.12 才有）：Windows、Linux 的打包脚本装 2.12.6，已经装了旧版也会换掉（GitHub 的机器上 rust-cache 可能留着旧的）。
- 插件只在 Rust 里用，页面不直接调它（没给 `updater:*` 权限）：页面调 `app_update_status` / `_check` / `_download` / `_restart` 四个命令，状态变了收 `{type: "app_update"}` 事件。
- 更新地址只有一个：`https://github.com/sol1560/Captae/releases/latest/download/latest.json`。草稿和预发布不算 latest，Release 点「发布」那一刻用户才查得到。
- 走 Captae 的代理设置（`net::effective`），连「不走代理的主机」一起：插件自己的 `.proxy()` 用 `Proxy::all`、不认例外，所以先 `no_proxy()` 清空，
  再用 `configure_client` 按算出来的代理加上（`app_update::with_proxy`，和 `net::build_with` 同一种写法）；读不出系统代理时什么都不设，交给插件自己读。
  插件用的是 reqwest 0.13，桌面端的 Cargo.toml 只为它打开 `socks` 特性（手动填 socks5 时也能用）。请求里没有任何标识用户的东西。
- latest.json 用 Tauri 的静态格式，五个键。插件先找「系统-架构-安装方式」，所以不写不带安装方式的 `linux-x86_64`，免得 deb 版拿到 AppImage：

| 安装方式 | 键 | 更新包 | 怎么装 |
|---|---|---|---|
| macOS | `darwin-aarch64-app` | `Captae_<版本>_aarch64.app.tar.gz` | 换掉 `/Applications/Captae.app`；没写权限时系统弹管理员密码框 |
| macOS（Intel） | `darwin-x86_64-app` | `Captae_<版本>_x64.app.tar.gz` | 同上 |
| Windows | `windows-x86_64-nsis` | 安装程序本身 `Captae_<版本>_x64-setup.exe` | passive 模式运行（只有进度条，不用点）；装之前 `installer-hooks.nsh` 结束安装目录里的附带程序（浏览器拉起的 captae.exe 也算）、把旧的 captae.exe 挪开（14.7） |
| Linux AppImage | `linux-x86_64-appimage` | `.AppImage` 本身 | 换掉 `$APPIMAGE` 那个文件 |
| Linux deb | `linux-x86_64-deb` | `.deb` | Captae 自己装（`app_update.rs` 的 `deb::install`）：`pkexec dpkg -i`，系统弹密码框；没有认证代理时退回 zenity / kdialog 问密码交给 `sudo -S`；用户取消就不装 |

- 安装方式靠 Tauri 打包时写进程序的标记（`__TAURI_BUNDLE_TYPE_VAR_DEB` / `_APP` / `_NSS`），三个平台的检查脚本都核对。
  不是打包出来的程序（开发时直接运行的、macOS 上不在 .app 里的）不更新。
- Tauri 读 latest.json 时先整体校验：一个平台的条目不完整，所有平台都查不到。生成它的脚本（15.6）缺一个就停。

**签名钥匙**：minisign 私钥 `keys/updater.key`（`cargo tauri signer generate` 生成，`keys/` 不进仓库），私钥的密码在维护者的钥匙串里
（服务名「Captae updater signing key」，账户 captae）；公钥写在 `tauri.conf.json` 的 `plugins.updater.pubkey`。
签名里写上版本号（tauri-cli 2.12 起的 `--app-version`），Captae 开着 `requireSignedVersion`：latest.json 说的版本和签名里的对不上就不装，
别人拿旧版本的包配一个新版本号骗不过去。只在维护者这台 Mac 上签，GitHub 的机器上不放私钥：GitHub 账号或某个 workflow 出了问题，别人也发不出能被装上的更新。
**私钥丢了，已经装上的 Captae 再也收不到更新**（只能请用户手动下载），私钥和密码各在维护者自己的密码管理器里备份一份。

### 15.2 什么时候查、下、装

- 打开 1 分钟后查一次，之后每 10 分钟看一眼离上次检查满没满 24 小时（电脑睡眠醒来也赶得上）。调试版可以用 `CAPTAE_TEST_UPDATE_DELAY=<秒>` 改第一次的等待。
- 「自动更新 Captae」（设置里的 `appAutoUpdate`，默认开）开着：查到新版就下载，插件下完先验签，存进 `<数据目录>/app-update/Captae_<版本>.<扩展名>`，
  latest.json 原文记在 `app-update/state.json` 的 `ready` 里：重新打开 Captae 后用 `Updater::restore_update` 不联网也能装，装之前 `Update::install` 再验一次签。
  关着：照样每天查，只在侧栏和设置里说有新版，用户点「下载并更新」才下（下好接着走「重新打开」）。
- 装有两个时机：
  - 点「重新打开」（`app_update_restart`）：有正在下载、正在录的任务时界面先问一句（重新打开后任务接着下，录到的直播下次打开时整理好）；装好后重新打开。
    Captae 重新打开时，下到一半的任务平时恢复成「暂停」（4.1、`queue.rs` 的 restore），所以装之前先把正在下载、排队的任务停下来记成「暂停」、
    在 queue.json 那一条上做记号 `held`（核心库 `hold_for_update`，马上写盘），新版打开、确认真的更新过以后把有记号、还暂停着的接着下（`release_held(true)`）；
    没装成就在这个进程里接着下，版本没变的重新打开只去掉记号。记号跟着任务走、不记任务号：任务号每次打开都重新排（原来记任务号，
    新版里对不上，Devin 的 Linux D5）。不先停下来的话，Windows 上更新插件先收拾（结束附带程序）再运行安装程序，中间被结束的 aria2c 会被记成下载失败（Windows U4）；
    另外核心库在 `tools::kill_all` 开始以后（`tools::quitting`）不再把出错结束的任务记成失败、不写 queue.json，正常退出时也一样。
    录直播的不停（重新打开后整理录到的部分）。退出时装的不停，下次打开照平时一样暂停着。
    macOS 要输管理员密码时，插件把系统的密码框交给主线程弹，所以装的那一步放在 `spawn_blocking` 里，不占着主线程。
    装好后不用 Tauri 的 `restart`，自己重新打开（`relaunch_after_exit`：一个 sh 等这个进程号没了再 exec，报错输出写进 `<数据目录>/relaunch.log`）：
    macOS 正式版 exec `open -n Captae.app`（Tauri 用 `open -n -g`，-g 不到前台，新进程自己去抢也抢不到：macOS 14 起不许从别的程序手里抢前台，Devin 的 macOS M2；
    本机实测用的测试版窗口一直藏着，没看出来）；设了 `CAPTAE_HOME`（测试数据目录）时直接运行程序，环境变量、参数原样（经 LaunchServices 打开的新进程拿不到 `CAPTAE_HOME`，
    测试版会去读写正式的数据、改浏览器里插件宿主的登记）。Windows 是安装程序装完自己打开；其余用 Tauri 的 `restart`。
  - 正常退出时（`RunEvent::Exit`，退出时的收拾做完以后）装上，装完不打开，下次打开就是新版。这些情况退出时不装：收到结束信号（退出流程只有 5 秒）、
    Windows 正在关机或注销（`GetSystemMetrics(SM_SHUTTINGDOWN)`）、deb（要输密码）、macOS 要输管理员密码的（主线程正在退出，弹不了密码框）、同一个版本已经失败 3 次。
  - deb 不交给更新插件装：插件在 pkexec 失败（包括用户在系统的认证窗口里点了「取消」）以后还会弹 zenity / kdialog 的密码框，那个也取消了就直接 `sudo dpkg -i`，
    sudo 不要密码的电脑上用户取消了照样装上（Devin 的 Linux D4）。Captae 自己装：pkexec 退出码 126（用户关了认证窗口）就不装；127（没有认证代理、没能认证）
    退回 zenity / kdialog 问密码交给 `sudo -S`，在那里点取消也不装；都弹不出来算失败。取消不算这个版本的失败（不影响自动下载），Captae 不关，
    设置里说「已下载好，上次没装成：取消了输入密码」。
    macOS 算「要输管理员密码」的：「应用程序」文件夹不能写，或者 Captae.app 本身不是这个账号的、没有写权限（另一个管理员拖进去的；换掉 .app 要把它挪到别的父目录下，只有父目录能写不够）。
- Windows：插件运行安装程序后直接结束进程，结束之前 `on_before_exit` 做退出时的收拾（`main.rs` 的 `cleanup_on_exit`：删 control.json、关给手机的服务、结束附带程序）。
- 失败：记在 `state.json` 的 `error`（查 / 下载 / 装哪一步出的错）和 `fails`（每个版本连着失败几次，用户取消输密码的不算），继续用现在的版本；同一个版本失败 3 次后不再自动下载、退出时不再自动装，等用户自己点。
  下载的包验签不对就删掉，下次重新下。
- 更新后第一次打开：`state.json` 里记的上一次运行的版本比现在的旧，界面提示一次「已更新到 x.y.z」，带「看看改了什么」（这一版的 Release 页）；失败记录清掉。
  主窗口拿到前面（`main.rs` setup 的最后，带 `--background` 的不动）。macOS 上光靠这个不够（新进程抢不到前台），主要靠上面不带 -g 的 `open -n`。
- 装不了（`blocked`）：`dmg`（在只读的磁盘映像里打开的）、`translocated`（从下载文件夹直接打开、被系统转移运行的）、`readonly`（AppImage 所在的文件夹不能写）、
  `no_pkexec`（deb 版没有 pkexec / zenity / kdialog）、`unsupported`、`test`（设了 `CAPTAE_HOME` 又用 GitHub 上的正式地址：测试版的标识不同，装上去就把测试版换成了正式版。
  程序里只看地址开头是不是 `https://github.com/`，不写完整的正式地址：三个平台的打包检查在程序里搜完整地址来确认编进去的是正式地址，写了常量测试包里也搜得到，Devin 的 Windows B1 / B2）。
  这些情况不下载，设置里说原因、给「去下载页」。

### 15.3 界面

- 设置 › 关于 Captae（`dialogs/Settings.tsx` 的 `AboutCaptae`）：版本和状态（已是最新 · 上次检查、正在下载和进度条、已下载好、有新版、装不了的原因、上次没更新成），
  右边一个按钮（检查更新 / 重新打开 / 下载并更新 / 再试一次 / 去下载页），下面「自动更新 Captae」开关（deb 版的说明写明要输密码）。
- 侧栏上手清单下面一行（`shell/AppUpdate.tsx`）：下好了是「更新到 x.y.z · 重新打开」，自动更新关着时是「有新版本 x.y.z · 更新」；装不了的不在这里出现。
  和上手清单同一种白底小卡片，出现和消失用 `Collapse`（高度 270ms / 200ms，减少动效时只淡入淡出，第一次挂载不播；一个版本只出现一次，属于偶尔出现的东西）。
- 重新打开前的弹窗用 affectUI 的 AlertDialog：新版本有说明时标题是「更新到 x」、先列这一版有什么，再说会打断的任务；有说明、或者有会打断的任务时才弹，都没有就直接装。
- **更新说明**（2026-11-30，跟 0.5.0 一起发）：每个版本一份 `apps/desktop/release-notes/<版本>.json`（`{"version", "notes": {语言: [一条条]}}`，8 种语言，每条一句话，`**粗体**` 开头当小标题，按文字渲染不当 HTML）。
  - 更新前：发版时 `release-sign-updates.sh` 把这一版的 `notes` 压成一行 JSON 写进 latest.json 的 `notes`；后端查到新版、下载时记下 `Update.body`，已经下好的从 `Ready.raw` 里取，
    状态里多 `notes`（原文），界面（`lib/releaseNotes.ts`）解析、按界面语言挑（繁体中文没有用简体，其余没有用英文）。0.4.0 及以前发的是一句「Captae x: 网址」，认不出就只显示版本号；
    0.4.0 及以前的 Captae 也不认新格式，所以更新前看得到说明是从 0.5.0 往后的版本才有。
  - 更新后第一次打开：应用里用 `import.meta.glob` 打包了所有版本的说明，弹「已更新到 x」（affectUI Dialog），从 `updatedFrom` 之后到当前版本的都列出来（跨了几版按版本分组、新的在前），
    按钮「在网页上看完整说明」「好的」；应用里没有这一版的说明时退回原来的提示条。一个进程里只弹一次，下次打开 `last_run` 已经是新版，不再弹。
  - 设置 › 关于：有新版（能下、下载中、已下好）时「x 有什么新内容」，平时「这一版有什么新内容」，点了在下面展开（Collapse）。
  - 动效：两个弹窗都用 affectUI 弹窗自带的（MOTION.md g），设置里的展开用 Collapse（MOTION.md 1.2）；一个版本最多出现一次，属于「偶尔」，不另加动效。
  - `python3 scripts/i18n.py check` 查说明文件（简体中文、英文要有，条数一样）；`--strict` 时 8 种都要有，而且要有 tauri.conf.json 当前版本的那一份。
- 演示后端带 `&upd=idle|available|downloading|ready|failed|dmg|deb|updated` 看各种样子（`dev/mock-update.ts`，现在是 0.4.0 → 0.5.0，说明用 release-notes 里 0.5.0 那份；
  `&upd=updated&from=0.4.0` 只跨一版，默认从 0.3.0 跨两版；`&notes=old` 看老格式）。

### 15.4 浏览器插件和宿主跟着换

插件是「加载已解压」装的，文件夹在安装包里（macOS、AppImage 是拷出来的一份，见下面）。Captae 换成新版以后，文件夹里已经是新文件，但浏览器里跑的还是旧代码；浏览器先前拉起的宿主进程也还是旧程序。
- 宿主：桌面端的 `/v1/hello` 回复带上自己的版本，宿主的 `hello` 回复里给插件 `appVersion`。宿主发现桌面端比自己新时，回完手头的消息就退出（`native_host.rs` 的 `stale`），
  插件下次连接时浏览器起的是新程序。只在桌面端比宿主新时退出，不会来回重启。
- 插件（`background.js` 的 `followApp`）：Captae 比插件新、插件又是「加载已解压」装的（`management.getSelf().installType === "development"`）时，`chrome.runtime.reload()` 从文件夹重新读一次；
  同一个版本只试一次（`storage.local` 的 `reloadedFor`；换到这一版以后记号清掉，装回旧版再更新一次照样跟）。重新加载前先看文件夹里的 `manifest.json` 是不是新版（「加载已解压」的插件，浏览器每次都从磁盘读）：拷出来的文件夹要等新版 Captae 打开才更新，原来不看，先换新版、过一会儿才打开的人，仅有的一次机会读到的还是旧文件。插件等 hello 的回话最多 10 秒（原来 4 秒：Captae 正忙时宿主要问几次、最多约 7 秒才回，机器很忙时开着的 Captae 会被当成没开，换版本也跟着晚一分钟）。重新加载后还是旧的（用户是从别的文件夹装的），记下 `stale`，工具栏面板里说「插件比 Captae 旧，到扩展程序页面点「重新加载」」并能打开那个页面，
  桌面端「浏览器插件」页也这么说。网页里的旧部件在插件重新加载后自己拆掉（`content.js` 的 teardown，原来就有）。
- Linux 的 AppImage：给用户「加载已解压」的插件文件夹原来在 AppImage 的临时挂载点里（`/tmp/.mount_xxx/…`），Captae 一退出就没了。
  改成和宿主一样拷一份到数据目录的 `extension/`（`ext_cmds::stable_extension_dir`），内容变了才重拷，插件从这里重新加载自己。
- macOS：给用户的原来是 `Captae.app/Contents/Resources/extension`，浏览器选文件夹的窗口把 .app 当成一个文件，灰的、点不进去（2026-12-28 用户群里报的）。按 ⇧⌘G 粘贴 .app 里的位置也不行：那位用户的录屏里，一确认整个窗口就关了，Chrome 不报错、也没装上（原因没查实）。
  改成打开「浏览器插件」页或者点「安装插件」时拷一份到「影片 › Captae」的 `Captae Extension/`。不放数据目录：它在「资源库」里，选文件夹时默认看不见。
  没拷过的不在启动时建。以前从 .app 里装上的照样能用，也照样跟着换。「浏览器插件」页第三步在 macOS 上先教从访达拖进去（1.1.0 先教选文件夹，群友还是在窗口里找灰的 Captae.app）。
- 拷出来的这份在启动时先更新、再开本机控制接口：插件从接口听说 Captae 更新了就重新加载，同一版只试一次，晚了会读到旧文件。

### 15.5 yt-dlp 跟着换

打包时在自带的 yt-dlp 旁边写一个 `version.txt`（三个 fetch-sidecars 脚本）。自动更新装的 yt-dlp 比自带的旧时用自带的（`tools.rs` 的 `managed_ytdlp_in_use`）：
Captae 更新带来了更新的 yt-dlp、而 yt-dlp 的自动更新关着（或者还没来得及查）时，不再一直用旧的。老的安装包没有 `version.txt`，照旧用自动更新装的。

### 15.6 发版（接第 12 节、14.7）

- macOS：`scripts/build-release.sh` 在钉好公证结果以后，把 Captae.app 原样打成 `target/release/bundle/updater/Captae_<版本>_aarch64.app.tar.gz`
  （Tauri 打包时自己生成的那份在重签之前，不能用；先查没有硬链接，插件用 Rust 的 tar 包解不开硬链接；`COPYFILE_DISABLE`、`--no-mac-metadata` 不打进 ._ 文件和扩展属性），
  用 `scripts/sign-update.sh` 签名，`scripts/check-update-package.sh` 检查（签名；照插件的做法解开以后 codesign、Gatekeeper、公证结果、版本、符号链接数）。
- macOS 的 Intel 版：`release-winlinux.yml` 的 `macos-intel` 编好以后，`scripts/release-macos-intel.sh <标签>` 取回来走同样的步骤，更新包叫 `Captae_<版本>_x64.app.tar.gz`（第 12 节）。
  `release-sign-updates.sh` 只传更新包：`Captae_<版本>_aarch64.dmg`、`Captae_<版本>_x64.dmg` 两个安装包都要自己先传到草稿 Release。
- Windows、Linux：`release-winlinux.yml` 照旧在 GitHub 的机器上打包、检查、挂到草稿 Release，只多在日志里打印每个安装包的 SHA256（`CAPTAE-SHA256` 开头）。
  一个平台没打成就只重打那一个（`only`）；代码总取标签，检查脚本取运行流水线的那个提交，这时签名脚本用 `--run "<第一次> <重打那次>"` 把两次的日志都给它。
  编译器钉在候选包测过的那一版（流水线里的 `RUST`），不跟着 stable 走。
- `scripts/release-sign-updates.sh <标签>`（维护者的 Mac 上）：下载草稿上的 Windows 安装程序、deb、AppImage，和 CI 日志里的 SHA256 对照，本机签名，
  生成 latest.json（五个键缺一个就停，这一版不发 Intel 的话加 `--no-intel`；`notes` 是 `apps/desktop/release-notes/<版本>.json` 的说明，没有这个文件或者 `i18n.py check --strict` 不过就停），上传 macOS 的两个更新包、五个 `.sig`、latest.json，再按 GitHub 给每个文件算的 SHA256 生成 `SHA256SUMS.txt`（本机有的逐个对照，不一样就停）。
  安装包已经在 `target/release/updater-<版本>/` 里、和 Release 上一样的不再下（网慢时可以先用别的办法下好）。只认草稿 Release。
- 发布前演练：`release-sign-updates.sh <标签> --no-upload --base-url http://127.0.0.1:<端口>` 生成一份指向本机的 latest.json，用本机测试服务和上一版的测试版更新过去。
- `scripts/check-bundle.sh`、`check-bundle-linux.sh`、`check-bundle-windows.ps1` 各加一项：安装方式标记、更新公钥和 tauri.conf.json 一致、更新地址是正式地址、自带 yt-dlp 的 `version.txt`。

### 15.7 测试

- 单元测试：`app_update.rs`（文件名、版本比较、装不了的判断、记录的读写）、`ext_cmds.rs`（插件文件夹拷贝；拷到「影片」那条只在 macOS 跑）、
  `tools.rs`（自带的和自动更新装的 yt-dlp 哪个新）、`native_host.rs`（hello 带上 Captae 的版本）。
- 实测用的程序：测试标识、`LSUIElement`、窗口一开始就藏着，更新地址在编译配置里换成本机的 http 测试服务（`dangerousInsecureTransportProtocol` 只在测试编译里开），
  维护者本机的脚本在 `work/updater/`。不在别人正用着的电脑上起会显示窗口的测试版（第 11 节）的规矩一样适用。

### 15.8 用户交流群的邀请

2026-12-27 加（跟 1.0.0 一起）。打开 Captae 时弹一次「加入 Captae 用户交流群」，两个二维码：微信群、QQ 群（带群号）。之后从「设置 › 关于 Captae」的「用户交流群」打开。

- **只在界面是中文（简体、繁体）时有**：群里说中文。别的语言没有弹窗，设置里也没有这一行；网页版没有（那里是自己部署的人）。
- **什么时候弹**（`lib/community.ts` 的 `watchInvite`）：一辈子自动弹一次，关掉就算看过（界面偏好 `communityInvite`）。排在上手引导、更新说明、「重新打开」的询问和别的弹窗后面，
  它们都关了以后隔 700ms 再弹；输入框里已经有字时这次不弹，下次打开再说。从 0.5.0 更新上来的人先看「已更新到 1.0.0」，关掉以后看到邀请。
- **群信息放在公开仓库里**（`apps/desktop/community.json`）：微信群的二维码 7 天就过期，写死在程序里没用。后端（`src-tauri/src/community.rs` 的 `community`）要显示的时候才去
  `raw.githubusercontent.com` 读 `main` 上的这个文件（走 Captae 的代理设置，最多等 4 秒，不带任何个人信息），读不到就用编进程序的那一份。
  **换微信码**：微信里点群二维码图、识别出 `https://weixin.qq.com/g/…` 的链接，改 `url` 和 `until`（图上写的「某月某日前」），推上 `main` 就行，不用发版。
  到了 `until` 那一天（北京时间）微信群自己不再显示，只剩 QQ 群；想撤掉哪个群，把它改成 `null`。
- 只认 `https://weixin.qq.com/g/` 和 `https://qm.qq.com/` 开头的链接：这个文件万一被改坏，也不会让 Captae 画出别的网站的二维码。
- 二维码是程序按链接画的（`parts/Qr.tsx`，和手机配对共用），不放图片：黑白、够大，深色背景上也扫得出。
- 演示后端带 `&invite` 弹出来（`&invite=qq` 微信群过期）；不带时当作看过了，截图里不会冒出来。测试版设 `CAPTAE_TEST_COMMUNITY=<地址>` 换一个读的地方（只有调试编译认）。
- 动效：弹窗用 affectUI 自带的（MOTION.md g），复制群号的图标是 c7，不另加。

## 16. 后端接口只做一份（`crates/captae-core/src/ops/`、`crates/captae-api`）

2026-12-03 加（1.0 第 1 阶段）。网页版、局域网里的手机、公网上的手机都要「从别处调 Captae」，1.0 之前这些能力只有桌面端的 Tauri 命令。
做法：命令里的逻辑搬进核心库，上面只写**一份** HTTP + WebSocket 接口，三个入口共用。

```
桌面端界面 ──Tauri invoke──────────────> *_cmds.rs（一两行的封装）─┐
手机（局域网）──HTTPS /v1/*，设备令牌──> captae-remote ────────────┼──> captae_core::ops ──> Core
网页版、不在家时的手机 ──（第 3 阶段）──> captae-server ─> captae-api ┘
```

| 入口 | 谁用 | 怎么认人 | 走哪里 |
|---|---|---|---|
| `Desktop` | 桌面端自己的界面 | 进程内 | Tauri 的 `invoke`，照旧 |
| `Lan` | 局域网里配对过的手机、平板 | 扫码配对的设备令牌，照旧 | `captae-remote` 自己的协议（`/v1/*`，两个手机 App 在用，不改） |
| `Web` | 公网上登录过的主人：网页版、不在家时的手机 | 通行密钥登录后的会话（第 3 阶段的 `captae-server`） | `captae-api` 的路由 |

### 16.1 核心库的 `ops`

`ops` 里每个函数对应一条命令（注释里写着是哪条），不依赖 Tauri，也不依赖核心库的 `desktop` 特性（手机端、以后的服务器不开它也能编）。
只有桌面端才做得了的那部分留在桌面端、通过参数传进来：放行 asset 协议的范围（`library::import` 的 `on_added`、`library::query` 回的 `items`）、
预设试运行每一步发给页面（`tasks::preset_trial` 的 `on_step`）、登录窗口的 cookie 存储（`login::LoginJar`：读出全部 cookies、按域名删）。

| 模块 | 里面是什么 |
|---|---|
| `app` | 启动快照 `boot`、保存位置的说法、外部工具状态、装语音转文字、下载引擎的状态和更新、代理状态、预设的步骤认不认得 |
| `tasks` | 五个后台任务（转换、字幕、剪辑、剪出句子、拼接）和预设试运行：起任务、做完把结果放进素材库挂在原素材下面 |
| `edit` | 简单剪辑（6.2）：读写剪辑方案、按方案导出，时间轴的关键帧、小图、带范围的波形 |
| `library` | 素材库一页、标签、移除、逐句字幕、搜台词、查重（`downloaded`，插件宿主的 `native_host::check` 转调它）、胶片条和波形的缓存、网站字幕列表、放进素材库、整站的定格版 |
| `category` | 分类的增删改、合并、排序、把素材放进分类、「用 AI 整理」的估算 / 提议 / 确认 / 放弃、给未分类的归类、清 AI 标签、测试连接 |
| `subs` | 订阅页的六条命令 |
| `login` | 设置里「已登录的网站」：列出来、退出 |
| `lan` | 手机能带什么、看到什么：加任务只认链接和四个选项，任务和素材里没有电脑上的路径。`captae-remote` 和 `captae-api` 的 `Lan` 入口用同一份 |
| `vision` | 搜画面：按一句话查画面、读状态、开关和下载模型，给手机看的样子（6.3） |
| `background` | 后台的几件事，见 16.4 |

### 16.2 `captae-api`

只是库，不含 `main`，**不管认证**：调用方先认好人，再说自己是哪个入口（`router(core, 入口)` 或者 `Api::new(core, 入口).router()`，回一个 `axum::Router`）。
不同入口各建一个，各挂在各自认过人的那一段路由下面。它依赖核心库时不开 `desktop` 特性，测试就是在不开的情况下跑的。

- `POST /api/<命令名>`：请求体是参数对象（JSON），和 Tauri `invoke` 的参数一样（键名照界面传的写法，`assetId` 和 `asset_id` 都认）；没有参数时请求体可以是空的。
  成功回 200 和返回值。失败回**一句话的 JSON 字符串**，和 Tauri 命令 reject 的那句一样，界面现有的 `errText(e)` 不用改；
  状态码和 `X-Captae-Code` 头说明是哪一种：`403 NOT_ALLOWED`、`400 BAD_REQUEST`（参数不对）、`400 FAILED`（命令本身失败）。
  命令在另一个任务里跑：请求断了（页面关掉、超时）也跑完，不会留下一个做了一半、状态停在「进行中」的后台任务。
  网页版靠这一点，在时间长的命令被中间的代理掐断时跟着后台任务把结果等回来（9.3）。
- `GET /events`：WebSocket，原样转核心库的 `Event`（和桌面端的 `captae://event` 一样）。另外两种不是核心库发的：
  `{"type": "preset_step", "task", "step"}`（预设试运行的一步）、`{"type": "import", "done", "total"}`（放进素材库的进度，桌面端是 `captae://import`）。
  不先发快照（页面自己调 `boot`）；推得太慢落下了发 `{"type": "resync"}`，页面重新调一次 `boot` 对齐。每 20 秒一个 ping。
  `boot` 的快照里带着还在跑的后台任务（`tasks`，`Core::tasks_now`）：页面每次连上事件连接都重新 `boot`，拿它对一遍自己记着的任务（9.3）。
- `GET /files?p=<路径>[&dl=1]`：按路径取文件，带 `Range` / `If-Range` / `ETag`。只给保存位置（影片 / 音乐 / 图片 / 文稿下的 Captae、设置里选的）和缩略图目录下面的；
  先把请求的路径解开符号链接再和同样解开过的目录比，`..`、指到外面的符号链接都落不进来。数据目录里除了缩略图一律不给（素材库、设置里有代理密码和 AI 模型的密钥、队列、设备令牌），
  就算保存位置被设成了包着数据目录的文件夹。不给的、不存在的、是文件夹的都回 404，回应里不说原因（记在日志里）。
  `dl=1` 按「下载到这台设备」给。存下的网页、SVG 一律按 `application/octet-stream` 给、带 `nosniff`：它们是别的网站的内容，按网页给就成了和界面同源的脚本
  （网页版要在新标签页里看存下的网页，第 3 阶段另想办法：单独的源或者沙盒）。

### 16.3 入口权限表（`crates/captae-api/src/table.rs`）

`COMMANDS` 里登记了 70 条命令各自能调的入口，**没登记的一律 403**（沿用 `captae-remote`「没列出来的一律拒绝」的做法）。先查表、再看请求体。

- `Desktop`、`Web`（主人）：70 条都能调。
- `Lan`（手机）：只有 14 条。`captae-remote` 现在的白名单对应的 6 条（`add_job`、`job_action`、`set_variant`、`choose_entries`、`library_query`、`library_get`），
  加上只读的 `library_categories`、`library_cues`、`library_cues_search`、`library_frames_search`（搜画面，6.3；开关、暂停、下载模型手机不能），和 1.0 第 4 阶段放开的 4 条：`edl_get`、`edl_set`、`library_keyframes`、`library_waveform`（回去的东西里没有路径）。
  `task_export_edl`、`library_frames_at` 回的是电脑上的路径，这个入口不给手机；手机导出、取时间轴的小图走 `captae-remote` 里不带路径的写法（`/v1/exports`、`/v1/library/{id}/frame`，第 18 节）。
  改设置、删素材、整理分类、订阅、转换这些手机都不能。
  手机也不能连 `/events`、不能取 `/files`：事件里有完整的设置和电脑上的路径，`captae-remote` 给手机的是筛过的事件、按素材编号取的文件。
- 桌面端另外 62 条命令不在表里：它们要的是用户面前那台电脑的窗口、访达、剪贴板、浏览器、登录窗口、应用内更新、本机 MCP 配置、主窗口里的原生播放器、Mac 上的「音乐」，在服务器上没有意义。
  `table.rs` 的 `ELSEWHERE` 逐条记着它们在网页版（第 3 阶段）换成什么。70 + 62 = 132，就是桌面端全部的 Tauri 命令（S3 归类时是 59 + 43 = 102，1.0 加了 `engine_parts`、只在桌面端有的 `open_licenses`，简单剪辑的 5 条（`edl_get`、`edl_set`、`task_export_edl`、`library_keyframes`、`library_frames_at`），和搜画面的 3 条（`library_frames_search`、`frame_index_status`、`frame_index_set`），和只在桌面端有的播放器 5 条 `player_*`：网页版用浏览器的 `<video>`；加入 Apple Music 的 6 条 `music_prepare`、`task_music_add`、`music_reveal`、`music_permission`、`music_open_privacy`、`pick_image_file`，和对歌词时间的组件 2 条 `music_pack_install`、`music_pack_remove`，都只在 macOS 注册，网页版没有 Apple Music，6.4；素材库多选以后一起移到废纸篓的 `library_trash_many`，issue #21，网页版的界面一条条调 `library_trash`；桌面端导入 cookies.txt 的 `login_import_cookies`，issue #17，网页版是上传），测试里核对这个数。

除了「能不能调」，有几条命令按入口多管一层参数（`guard.rs`）：

| 入口 | 命令 | 规则 |
|---|---|---|
| `Lan` | `add_job` | 只认 `url`、`quality`、`format`、`audio_only`、`preset`，带了别的字段（保存位置、yt-dlp / ffmpeg 参数、请求头、cookies）整个拒掉；只认 http / https；来源记成 `remote:<设备名>` |
| `Lan` | `library_query` | 一页最多 200 条，不给是 60 |
| `Lan` | 回去的任务和素材 | 没有电脑上的路径（`ops::lan` 的 `strip_job` / `strip_asset`），封面只说有没有 |
| `Web` | `add_job` | 不许带保存位置 `output_dir` 和原始参数 `raw_args` |
| `Web` | `set_settings` | 不许改保存位置 `saveDir`（网页版的保存位置固定在数据卷里，设置里只读） |
| `Web` | `library_import` | 只认保存位置下面已有的文件（网页版放文件进来是上传，第 3 阶段做） |
| `Web` | `save_dir_label` | 没改过保存位置时给真实的路径（「影片 › Captae」这种系统文件夹的叫法在服务器上没有意义） |

**加一条命令**：① 逻辑写进 `captae_core::ops`；② 在 `table.rs` 的 `COMMANDS` 里登记命令名和能调它的入口；③ 在 `cmds.rs` 的 `run` 里接上（取参数、调 `ops`）；
④ 桌面端加同名的 Tauri 命令（一两行，调同一个 `ops` 函数），登记进 `main.rs` 的 `invoke_handler`；⑤ `captae-api` 的测试里至少调一次（有一条测试会查表里的命令是不是都接上、都调过）。
手机也要能调的话，登记时带上 `Lan`，并且想清楚它回去的东西里有没有电脑上的路径。

### 16.4 后台的几件事（`ops::background`）

常驻的进程（桌面端，以后的服务器）启动时调一次 `ops::background::start(core)`；命令行、MCP 临时起的 `Core` 不调。间隔是 1.0 之前写在桌面端 `main.rs` 和 `subs_cmds.rs` 里的，原样搬过来：

| 什么时候 | 做什么 |
|---|---|
| 马上 | `subs::reconcile`：订阅和恢复好的队列对一遍账（4.12） |
| 启动 20 秒后 | `categorize::sweep`：素材库整理过、开着自动归类时，补上还没归类的 |
| 启动 30 秒后 | `subtitle::backfill_cues`：给旧素材回填逐句字幕，一次最多 500 条，读进了就发素材库事件（6.0） |
| 启动 60 秒后，之后每 10 分钟 | 看一遍到期的订阅，有就查，查出新的发 `subs` 事件（4.12） |
| 启动 10 秒后，之后每 15 秒 | 看一眼有没有到点的直播间，每个一分钟查一次（`live::check_due`，4.12） |
| 启动 45 秒后，一直转 | 搜画面的后台队列（`vision::index`，6.3）：一条条看素材里的画面，空闲时做；间隔写在 `vision/index.rs` |

`start` 里要起 tokio 任务：桌面端的 `setup` 跑在主线程上、不在运行时里，所以包一层 `tauri::async_runtime::block_on`。
回的 `Background` 丢掉不会停（桌面端一直跑到退出），服务器收到停止信号时可以调 `stop()`。测试用 `start_with` 把间隔换成几十毫秒。

### 16.5 `captae-remote` 跟着变的

协议不变（`crates/captae-remote/CLIENT.md`）。加任务和读取信息时对链接的检查、任务和素材给手机看的样子改成调 `ops::lan`；
`GET /v1/library` 多一个可选的 `category`（分类编号，0 = 未分类）；新加三个只读接口 `GET /v1/categories`、`GET /v1/cues`（某条素材的逐句字幕）、`GET /v1/cues/search`（搜台词）。
旧客户端不带新参数时行为不变；新客户端连旧的电脑端时，这三个新接口回 403 `NOT_ALLOWED`，带 `category` 的请求回 400。

第 4 阶段（2026-12-03）又加了一批给手机的接口，和一份「这台电脑会什么」的清单，让新 App 连旧电脑端时不用靠碰 403 / 400 来试：见第 18 节。

### 16.6 这一阶段没做的

（前三条第 3 阶段做了，见第 17 节。）

- 登录、会话、限速、Origin 核对、静态文件：都是第 3 阶段 `captae-server` 的事，`captae-api` 不管。
- 前端的 HTTP 版 `bridge.ts`：没写，界面没动。
- 基于文件的登录存储（`login::Store` 和 `ops::login::LoginJar` 的服务器版）：没写。没有存储的入口，「已登录的网站」照样列（都是没登录），退出只是让 Captae 忘掉这个网站。
- `/files` 只认目录，不认「素材库里登记了、但在保存位置以外」的单个文件（桌面端拖进来的本机文件）：网页版放文件进来是上传到保存位置，用不上。
- 桌面端自己没有改成走 `captae-api`：界面照旧用 Tauri 的 `invoke`，两边调的是 `ops` 里同一批函数。


## 17. 服务器程序（`crates/captae-server`，自己部署的网页版）

2026-12-03 加（1.0 第 3 阶段 A 块）。一个进程，浏览器打开它：认领、设通行密钥、填代理，进主界面，下载的东西存在服务器上，在浏览器里播。
界面还是 `apps/desktop/src/` 那一套 React，和后端说话的那一层按构建换成 HTTP 的。镜像在 `deploy/docker/`。

```
浏览器 ──┬─ GET  /、/assets/*            主界面（登录过才给）              web.rs
         ├─ GET  /_login/*               登录前的几页（不用登录）          web.rs
         ├─ *    /auth/*                 认领、通行密钥、恢复码、访问密码   auth.rs
         ├─ POST /api/<命令>             先查服务器自己的命令（cmds.rs），没有再交给 captae-api（入口 Web）
         ├─ GET  /events（WebSocket）、GET /files                           captae-api
         └─ POST /upload?name=…          上传                              upload.rs
浏览器插件 ── /ext/v1/*（设备令牌）                                         ext.rs
手机 App ──── /v1/*（范围 phone 的设备令牌）                                 phone.rs → captae-remote 的那份白名单路由（17.11）
```

### 17.1 结构

| 文件 | 里面是什么 |
|---|---|
| `lib.rs` | `Srv`（全部状态）、路由、**门**（`gate`：认人、核对 Origin、加安全头）、`/auth/*` 的处理函数、`POST /api/<命令>` |
| `config.rs` | 环境变量（17.2） |
| `auth.rs` | 认领码、通行密钥（`webauthn-rs` 0.6，MPL-2.0，纯 Rust）、恢复码、访问密码（argon2id）、会话、设备令牌 |
| `limit.rs` | 登录那几个入口的限速 |
| `cmds.rs` | 服务器才有的命令，和几条 `captae-api` 的命令在这里多做的一点 |
| `status.rs` | `server_status`、`server_about`、`server_check_update`、`proxy_test` |
| `play.rs` | 这条素材浏览器放不放得了（ffprobe 看编码） |
| `upload.rs` | 上传 |
| `ext.rs` | 给浏览器插件的地址 |
| `phone.rs` | 给手机 App 的地址（`/v1/*`）：认人、配对、开关（17.11） |
| `web.rs` | 界面的静态文件、页面的内容安全策略 |
| `main.rs` | 入口、停止信号、`healthcheck` 子命令 |

核心库用 `Core::open_server` 打开（默认拦内网地址、直链用自带下载器，第 4 节），目录是 `Paths::portable(<数据目录>)`：一个卷里 `data/`（库、设置、队列）、`Movies/`、`Music/`、`Pictures/`、`Documents/`。
`ops::background` 的几件事在监听之后起起来（订阅到点自己查）。

**谁能进来只在一个地方管**：`gate` 用 `layer` 挂在整个路由上，静态文件和找不到的路径（fallback）也过它（用 `route_layer` 管不到 fallback，验证 S3 时漏过一次）。
不带会话能到的只有 `is_public` 列的：`GET /healthz`、`GET /auth/state`、登录的八个 `POST /auth/…`、`POST /v1/pair`（手机拿配对值换令牌）、`/_login/` 下面的文件。`/ext/` 下面认设备令牌、不认会话；`/v1/` 下面认范围 `phone` 的设备令牌（17.11）；别的一律要会话，没有就是 401
（浏览器直接打开页面时 401 的正文是登录页，照常显示）。测试 `everything_needs_a_session_except_the_allow_list` 把登记的路径、每一条命令和一批随手编的路径不带会话各请求一遍。
改东西的请求（不是 GET / HEAD）带了 `Origin` 就必须是对外地址；WebSocket 一定要有 `Origin` 而且对得上。

**服务器才有的命令不进 `captae-api` 的权限表**（那张表核对的是桌面端的全部命令）：`cmds::SERVER_COMMANDS`，都要会话。
`server_status`、`server_about`、`server_check_update`、`proxy_test`、`passkey_list`、`passkey_add_start`、`passkey_add_finish`、`passkey_remove`、`recovery_status`、`recovery_regen`、
`password_change`、`session_logout`、`cookies_list`、`cookies_upload`、`cookies_remove`、`ext_devices`、`ext_revoke`、`ext_approve`、`extension_status`、`library_delete`、`library_trash`、
`phone_status`、`phone_enable`、`phone_pairing`、`phone_revoke`（手机，17.11）。
其中 `extension_status`、`library_trash` 和桌面端的命令同名（界面调的就是这两个名字）：服务器先查自己的，回的是服务器上的意思（有没有插件拿着设备令牌连着；直接删文件）。
返回的形状见 `apps/desktop/src/web/types.ts`，演示数据（`src/dev/mock-web.ts`）是同一个形状。
另外四条 `captae-api` 的命令在这里多做一点：`boot`（页面带上浏览器的语言 `lang`，回的 `systemLang` 就是它；设置里没指定语言时服务器生成的文字也用它，记在库里）、
`set_settings`（改回「跟随浏览器」时用记下的那个）、`library_get` / `library_query`（素材带上 `play`）。
记下的语言（`server_kv` 的 `browser_lang`）下次启动时核心库在恢复队列之前就套上（`open_mode`）：恢复时写进任务记录的那句「…任务已恢复，点继续接着下」才不会是容器的系统语言。

### 17.2 环境变量

配置只靠环境变量。

| 变量 | 默认 | 说明 |
|---|---|---|
| `CAPTAE_HOME` | `/data` | 数据目录。要能写：容器里是普通用户（uid 10001），写不了时启动就退出，日志里写怎么改（`chown` 或 `--user`） |
| `CAPTAE_LISTEN` | `0.0.0.0:$PORT`，`PORT` 没设是 8787 | 监听地址。认平台给的 `PORT` |
| `CAPTAE_ORIGIN` | 没有 | 对外地址（`https://captae.example.com`）。没设时认 Railway 的 `RAILWAY_PUBLIC_DOMAIN`；都没有时按每个请求的 Host 判断（日志里说明）。放到公网上请设成固定的 |
| `CAPTAE_SETUP_TOKEN` | 没有 | 预设的认领码（16 个字母或数字，横线随意）。设了日志里不把它打出来 |
| `CAPTAE_ALLOW_PASSWORD` | 关 | `1`：允许访问密码 |
| `CAPTAE_TRUST_PROXY` | `0` | 前面有几层自己的反向代理。0 = 来源地址就是连接的对端，不信 `X-Forwarded-For`；n = 取它从右数第 n 个；对外地址按 Host 判断时也才信 `X-Forwarded-Proto` |
| `CAPTAE_RESET_LOGIN` | 没有 | `password`：清掉访问密码；`all`：通行密钥、恢复码、访问密码、会话、设备令牌全清。素材和设置不动。用完要去掉，不然每次启动都清 |
| `CAPTAE_UPLOAD_MAX_MB`、`CAPTAE_UPLOAD_TOTAL_MB` | 4096、8192 | 上传：单个文件、同时在传的总量 |
| `CAPTAE_WEB_DIR` | 程序旁边的 `web/` | 界面的文件（`npm run build:web` 的产物） |
| `CAPTAE_SIDECAR_DIR` | 没有（从 PATH 找） | 随镜像带的 ffmpeg、ffprobe、aria2c、deno 和 `yt-dlp/` 所在的目录 |
| `CAPTAE_DEPLOY` | 有 Railway 的变量是 `railway`，否则 `docker` | `docker` / `railway` / `cloudflare`，只决定「怎么更新」写哪一种 |
| `CAPTAE_IMAGE` | 构建时写进镜像 | 「关于」里显示的镜像名 |
| `CAPTAE_SUBS_EVERY_SECS` | 600 | 订阅多久看一遍到期的（最小 5，测试用） |
| `CAPTAE_BROWSER` | 没有 | 无界面浏览器的路径（4.8，抖音的第三条路） |
| `CAPTAE_LOG` | `info` | 日志级别（`tracing` 的过滤写法） |
| `CAPTAE_S3_BUCKET` | 没有 | 设了就是把下完的文件存到 S3 兼容的对象存储（17.9），这是桶名。不设就是本地卷 |
| `CAPTAE_S3_ENDPOINT` | 没有 | 对象存储的接口地址（`https://<账号>.r2.cloudflarestorage.com`、`http://minio:9000`）。**直接用密钥**时设它和下面一对密钥 |
| `CAPTAE_S3_ACCESS_KEY_ID`、`CAPTAE_S3_SECRET_ACCESS_KEY` | 没有 | 访问密钥 |
| `CAPTAE_S3_GATEWAY` | 没有 | **经网关**：一个不验签名的 S3 兼容地址，这个进程里不放任何密钥，限时地址也问它要（Cloudflare 上是外面那个 Worker，17.10）。和 `CAPTAE_S3_ENDPOINT` 只设一个 |
| `CAPTAE_S3_REGION` | `auto` | 区域（R2 是 `auto`，MinIO 默认 `us-east-1`） |
| `CAPTAE_S3_PREFIX` | 空 | 键的前缀（一个桶里放几样东西时用） |
| `CAPTAE_S3_PATH_STYLE` | `1` | 路径风格（`<地址>/<桶>/<键>`）。`0`：虚拟主机风格（`<桶>.<地址>/<键>`） |
| `CAPTAE_S3_PUBLIC_ENDPOINT` | 没有 | 浏览器用的地址（限时地址里的主机）。服务器连的是内网地址、浏览器要用另一个时才设 |
| `CAPTAE_S3_PROVIDER` | 按地址猜 | 界面上写的名字（Cloudflare R2、Backblaze B2、MinIO……） |
| `CAPTAE_S3_PART_MB` | 32 | 比它大的文件分段传，每段这么大（5 到 512） |
| `CAPTAE_S3_URL_TTL_SECS` | 21600 | 限时地址的有效期（60 秒到 7 天） |
| `CAPTAE_SCRATCH_KEEP_SECS` | 600 | 对象存储下，取回临时盘的文件没人用以后留多久 |
| `CAPTAE_INTERNAL_KEY` | 没有 | 「忙不忙」那个内部入口（`/internal/*`）的口令，至少 16 个字符。没设就没有这个入口 |
| `CAPTAE_BUSY_HOOK` | 没有 | 从闲变成忙的那一刻去叫一声的地址（带着上面的口令）。给按用量计费的平台外面的调度用 |
| `CAPTAE_DB_REPLICATED` | 关 | `1`：库有别的程序在持续复制（Litestream），退出时不自己并预写日志 |
| `CAPTAE_QUIT_MS` | 2500 | 收到停止信号以后最多再等多久就退出（200 到 10000） |
| `CAPTAE_ENGINE_UPDATE` | 开 | `off`：不自动更新下载引擎（磁盘是临时的平台上更新留不住，靠换镜像更新） |
| `CAPTAE_SUBS_DUE_SECS` | 没有（6 小时） | 订阅多久算到期，最小 60。只给测试用 |
| `CAPTAE_BOOT_NOTE` | 没有 | 启动脚本记下的几样（一段 JSON），原样放进「忙不忙」的回答里。Cloudflare 的启动脚本设 |

### 17.3 登录

只有一个主人。

- **认领码**：没有主人时启动打一行 `CAPTAE_CLAIM_CODE=XXXX-XXXX-XXXX-XXXX`（16 位，去掉了 0 O 1 I）。输对了给这个浏览器一张 30 分钟的票（Cookie `captae_setup`），
  拿着票才能建第一把通行密钥或设访问密码；建好那一刻认领码和所有票作废。所以认领以后换个地址（127.0.0.1 换成 localhost）还能再输一次。
  输错回「还能试几次」，10 次换一个新的（打在日志里，预设的那个被换掉以后重启也不再认）。没人认领时重启，认领码不变。有了主人以后重启不再打。
- **通行密钥**：域名（RP ID）是对外地址的主机名，每把记着注册时的域名，只在那个域名下能用（换了域名用恢复码进来再加一把）。
  **对外地址是 IP 时照常启动**，这个地址下没有通行密钥那一套（`webauthn_for` 回 None），登录页据 `GET /auth/state` 的 `webauthn`、`passwordAllowed` 和浏览器的 `isSecureContext`
  决定画哪一页：能用 → 设通行密钥；`127.0.0.1` → 换成 localhost；局域网 IP → 开了访问密码就设密码，没开就是说明页。
  第一把建成时给 8 个恢复码。再加一把是两条命令（`passkey_add_start` → 浏览器的系统窗口 → `passkey_add_finish`）。最后一把不让删，除非开着访问密码而且设过。
- **恢复码**：10 位、五个一组，每个用一次，只存 argon2id 的哈希（一组共用一个盐，登录时算一次）。重新生成时原来的全部作废。
- **访问密码**：`CAPTAE_ALLOW_PASSWORD=1` 才有，至少 12 位，argon2id。没有恢复码，忘了用 `CAPTAE_RESET_LOGIN` 重来。设过以后把开关关掉：这条路没有了，不会变回没人认领。
  改密码时别处用密码登录着的会话一起退出（现在这个除外），和删通行密钥时一样：密码漏了才会来改，拿旧密码登录着的不该还能再用 30 天。用通行密钥、恢复码登录的不受影响。
- **会话**：Cookie `captae_session`，`HttpOnly`、`SameSite=Strict`、30 天，对外地址是 https 时加 `Secure`。库里只存令牌的 SHA-256。
- **限速**（`limit.rs`，只数失败的）：按来源地址，15 分钟里 5 次就锁，60 秒起每次翻倍、最长 1 小时，成功清零，IPv6 按前 64 位算；
  全局（每个入口各算各的）15 分钟里 30 次锁 60 秒，锁过以后这个时间窗里次数不清零、每再失败一次再锁 60 秒，等这 15 分钟过去才从头数
  （锁完就清零的话是每分钟又能试 30 次，一天四万次；现在每 15 分钟 40 多次，一天四千次左右）。
  **通行密钥登录两道都不进**（2026-12，安全扫描 F22）：断言猜不出来，锁了只会锁住主人（同一个网络里别人交 5 次假的，主人在那儿就登录不了）。别人把恢复码、密码两个入口顶住，有通行密钥的主人照样进得来。
  只限没用掉的登录票有几张（F2，`auth.rs`）：一个来源最多 300 张，到顶丢它自己最早的；总数到 5000 张丢占得最多的那个网段的。原来满 2000 张就不分来源丢最早的一半，不登录的人一直要票，主人的那张几秒就没了。
  锁着时直接回 429 和「等多少秒」，不去验。记在库里，重启不清零。
  **恢复码、访问密码这两个要算 argon2 的入口一次只验一个**（`auth.rs` 的 `verify_gate`）：「看锁没锁 → 验 → 记失败」中间不让别的请求插进来。
  失败要等验完才记，同时到的一批请求不然都过得了「看锁没锁」，限速对并发不成立；而且每个各占 19 MiB，不登录就能把小内存的容器顶爆。
- **设备令牌**（浏览器插件；手机的是另一种范围，怎么发见 17.11）：插件自己生成一个验证值，带着它的 SHA-256 打开 `/connect?challenge=…&browser=…&os=…&version=…`；主人登录后在那一页点「允许」（`ext_approve`）；
  插件拿验证值 `POST /ext/v1/token` 取令牌（`cpd_…`），十分钟内、许可只用得了一次。令牌不经过网址和页面。库里只存哈希，能列出来、能吊销。
  刚发出去的那一份在内存里留一分钟：回话在路上丢了、插件拿同一个验证值再来问时回同一个令牌（不留的话令牌发了插件却没拿到，只能一直问到过期，服务器上还多一个没人用的设备）；吊销设备时这一份也不留。
  范围 `extension` 只到得了 `/ext/v1/me`、`add`（标成插件来的，内网地址一律拦，带了保存位置、原始参数这类字段整个拒掉）、`jobs`、`downloaded`、`cookies`（只收它说的那一个网站的，怎么筛见 17.4）。
  拿令牌调 `/api/*`、`/files`、`/events`、`/upload` 都是 401。
  - **配对码**（1.0 第 3 阶段 D）：`/connect` 的网址谁都能拼一个发给主人（带着他自己的挑战值），主人登录着又点了「允许」，对方就拿到一个令牌。
    所以批准页和插件面板各显示一个从挑战值算出来的短码：`SHA-256("captae-pair-v1:" + 挑战值)` 的前 6 个字节各取低 5 位，查认领码那张 32 个字符的字母表，写成 `K7M-2QX`（`ext.rs` 的 `pair_code`）。
    页面上写明只在自己从插件里发起连接、两边的码一样时点「允许」：别人给的链接，主人自己的面板上没有这个码。它不是密码（30 位），只用来认「这一次是不是我发起的那一次」。
    批准页的码是问服务器要的（命令 `ext_pair`）：用 http 的局域网地址打开时页面里没有 `crypto.subtle`；插件那头自己算（`extension/lib/server.js` 的 `pairCode`），两边用同一组例子测。
    网址里没有挑战值、样子不对时批准页不给「允许」，写「这一页要从插件里打开」。
  - 主人点「不允许」（`ext_deny`）：记下这个挑战值（之前点过「允许」的也收回），插件来取令牌时回 403 `DENIED`（只说一次），它马上停下；没点过的、过期的、取过的照旧是 401 `PENDING`。
    许可和拒绝都只在内存里、留 10 分钟（`Config::ext_grant_secs`，没有环境变量，测试里调短）。
  - `POST /ext/v1/job`（`{id, action}`）：插件对**自己加的**任务取消（`cancel`）、停止并保存（`stop`，录直播）、从列表里去掉（`remove`）；主人在网页上加的任务它看不到也动不了（404）。
    `add` 另外认 `record_live`（从现在开始录）和 `playlist_item`（多视频的帖子里只下第几个）。插件那头怎么用见第 8 节「我的 Captae 服务器」。

### 17.4 存在哪

登录相关的状态和交上来的 cookies 都在素材库那一个 SQLite 文件里（`library.rs` 末尾的 `SERVER_SCHEMA`，第一次调 `Library::server_db` 时建，桌面端和手机端不建），不另开文件：
以后按用量计费的平台上只要复制这一个库，全部状态就跟着走。

| 表 | 存什么 |
|---|---|
| `server_kv` | 认领码和输错的次数、主人的编号、访问密码的哈希、页面告诉的浏览器语言、上次查新版的结果 |
| `server_passkeys` | 通行密钥（只有公钥）、注册时的域名、名字、上次使用 |
| `server_recovery` | 恢复码的哈希、用没用过 |
| `server_sessions`、`server_devices` | 会话、设备令牌（令牌的哈希；`scope` 是 `extension` 或 `phone`） |
| `server_limits` | 限速的记录 |
| `server_cookies` | 交上来的登录状态，按网站归好（`login::site_key`；google.com 的跟着 YouTube） |

**已登录的网站**（`crates/captae-core/src/login_server.rs` 的 `ServerJar`）：同时实现下载时按域名读的 `login::Store` 和设置里用的 `ops::login::LoginJar`，所以下载带登录状态走的是桌面端同一条路（5.x）。
来源两个：上传 `cookies.txt`（`cookies_upload`，页面发文件的内容；Netscape 格式，最多 2 MB、5000 条，格式不对说是第几行，不把那一行的内容带出来）、插件交某个网站的。
同一个网站重新交一次整份换掉。cookie 的值不进日志、不进任何回应：列表里只有网站、条数、谁交的、最早过期的时间（测试里抓日志核对）。
插件交的按页面所在的网站筛。没有内置规则的网站（`host:主机名`）、页面在子域名上（app.example.com）时，登录用的 cookie 常常设在上级域名（.example.com）上：
这些也收，一起记在交的那个网站名下（下载时本来就认上级域名的，`Cookie::related_to`）。属于内置网站的、旁边的子域名的、只有一截的域名（`.example`）的照旧不收。
要求每条 cookie 自己算出来的网站和页面的一字不差的话，上级域名的全被丢掉：交上去显示成功，下载照样没登录。

**原来散在数据目录里的五个文件也在库里**（`crates/captae-core/src/state.rs`，1.0 第 3 阶段 B 块）：`settings.json`、`secrets.json`、`queue.json`、`logins.json`、`presets.json`。
`Core` 里有一个「状态存在哪」：桌面端、命令行、手机端是文件（一行为不变）；`Core::open_server` 是库里的 `server_state` 表，一个键一行（`settings`、`secrets`、`queue`、`logins`、`presets`），
值就是原来那个文件的内容。读写这五样的地方原来散在 `queue.rs` 里（`Settings::load` / `save`、`presets::load` / `save`、`Logins::load` / `save`、读写 `queue.json`），现在都经 `State` 的几个方法。
队列的内容没变就不写（库在持续复制，写一次就传一次）。
已经有这几个文件的数据卷第一次用新版打开时搬进库：库里还没有这个键的读进去，原文件改名成 `<名字>.migrated` 留着，每个文件记一行日志；库里已经有的以库为准（上次搬到一半），文件照样改名；
内容读不了的不搬、照样改名。旧版把密钥写在 `settings.json` 里的，搬进去以后分成两条。
所以服务器模式下数据目录里除了库（和它的预写日志）、缩略图、临时目录、保存位置里的文件，不再有记状态的文件。下载引擎的 `engines/state.json` 不算：它和更新下来的引擎放在一起，是缓存。

| 表 | 存什么 |
|---|---|
| `server_state` | 设置、AI 模型的密钥、队列、登录过的网站、预设 |
| `server_objects`、`server_uploads` | 对象存储：哪些文件已经传上去了；传到一半的分段上传（17.9）。用对象存储时才建 |

退出时把库的预写日志并回去（`wal_checkpoint(TRUNCATE)`）；库另有程序在复制时（`CAPTAE_DB_REPLICATED=1`）不并，留给它做最后一次同步。

### 17.5 和桌面端不一样的地方

- **设置**：回给页面的代理地址里密码是 `***`（`boot`、`set_settings` 的返回、`settings` 事件，`captae-api` 的 `guard.rs`）；页面原样发回来时放回存着的密码，
  条件是用户名没变、密码还是 `***`、**还是原来那台机器**（端口可以改，`keep_proxy_password`）。换了机器不放回：不然只要知道用户名（页面上本来就看得到），
  把地址改成别的机器、密码照写 `***`，服务器就带着真密码去连它（「测试代理」当场就连）。
  保存位置不能改；外部工具用哪个程序（`ytdlpPath`、`ffmpegPath`、`aria2Path`、`pythonPath`、`jsRuntimePath`）也不能从网页入口改，带了整个拒掉（400）：
  服务器上它们是镜像里带的、页面上没有这几栏，收下的话拿到会话的人就能让服务器把容器里任意一个可执行文件当成 ffmpeg 来启动。
  多一个只有主人能改的开关「也下内网里的东西」（设置里的 `blockInternal`，默认拦）；浏览器插件交来的地址不看它，一律拦。
- **文件**（`captae-api` 的 `files.rs`）：存下的网页（html / htm）按网页给，带 `Content-Security-Policy: sandbox`（不给 `allow-same-origin`，脚本也不给），拿不到这个域名下的 Cookie 和接口；
  别的能当网页执行的类型（svg、xml、xhtml、mht、pdf、js……）按下载给，同样带沙盒。所有文件带 `nosniff`。
  文件在对象存储里时（17.9）：普通的媒体回 302 指到限时地址；能执行的类型不给限时地址，内容经服务器转一道，这几个头照样带。`/files` 只许界面自己套进框里（`X-Frame-Options: SAMEORIGIN`），别的页面都是 `DENY`。
- **能不能在浏览器里放**（`play.rs`）：ffprobe 看编码，不看扩展名。画面 H.264 / VP9 / AV1 / VP8，声音 AAC / Opus / MP3 / Vorbis / FLAC / PCM 算放得了；别的在素材的 `play` 字段里说是画面还是声音放不了、是什么编码。
  结果按素材缓存（`asset_cache` 的 `play`，带着文件的大小和修改时间）。取一条素材时当场看，取一页时只带看过的、没看过的放到后台去看。界面怎么画不在这一块。
- **上传**（`POST /upload?name=…`，请求体就是文件）：只收视频、声音、图片；边收边写进 `<数据目录>/data/work/upload/`，收完才挪进保存位置、入库；
  超了上限、取消、断开时半成品删掉；进程被停掉、被系统杀掉时走不到那一步，所以启动时把这个目录整个清掉（一个半成品最大 4 GB，界面的用量里还看不到）。
  文件名只取最后一段、清掉路径符号，同名的加 (2)（对象存储里有素材用着的名字也算同名，17.9）。
- **删除**：没有废纸篓，`library_delete`（界面调的名字是 `library_trash`）直接删文件和记录（只删保存位置下面的；对象存储里的那一份和封面一起删，那边没删掉就不动记录）。先确认、几秒内能撤销是界面做的：过了那几秒才调。
- **测试代理**（`proxy_test`）：先连代理本身，再问出口（`https://ipinfo.io/json`，问不到退到 Cloudflare 的 `/cdn-cgi/trace`；都不要密钥），最后用下载时那条路（yt-dlp 带同一个代理）读一条 YouTube 公开视频。
  回 `ok` / `connect` / `verify` 三种。地点是「国家代码 · 城市」，界面按自己的语言把国家代码换成名字。不填代理就是测服务器直连。
- **查新版**（`server_check_update`）：读桌面端应用内更新用的那份清单（GitHub Release 的 `latest.json`）里的版本号，走设置里的代理，查不到不算错。容器里不自己更新，界面说明怎么换镜像。
- **停止**：收到 SIGTERM / SIGINT 停止接新请求、给正在下和排着队的任务做上记号（核心库给桌面端装更新用的那一套，`hold_running`，任务记录里写「服务器停止：先停下，再起来以后接着下」；要在结束子进程之前，不然被结束的下载会记成出错）、
  结束外部工具的子进程（`tools::kill_all`）、停后台循环、并回库的预写日志，整个收尾有 2.5 秒的上限（`CAPTAE_QUIT_MS`）。
  **下次启动接着下**：起后台那一步调 `release_held(true)`，有记号的任务自己继续（重启容器、换镜像、平台重新部署时服务器上没有人守着点「继续」）。
  主人自己暂停的、没收到信号就没了的（硬停、断电）没有记号，照桌面端的做法暂停着等人点
- **预设里「移动到…」「保存到…」**：服务器模式下目标一律落在保存位置下面（`presets.rs` 的 `move_dir`）。预设里指定的文件夹本来就在保存位置下面的照用；说「文稿」的去文稿那个保存位置，说「Final Cut」的去影片下面的「Final Cut 素材」；
  别的只取最后一段名字、放在影片下面。不这样的话默认的两个预设会把文件搬到容器的主目录里（不在数据卷上，换一次容器就没了），网页那头给的文件夹也能指到卷外面去。桌面端、手机端照旧。
- **直链**：服务器模式和 socks 代理下不交给 aria2c，用自带下载器（`engine/direct.rs`）。文件 8 MB 起、服务器认 Range 时分几路（设置里的「下载加速」，最多 8 路），每一路都过内网检查；不认 Range、不让同时连几路时退回一路。
  对方连上了却不发数据（不回响应头，或者发到一半停住）时等 60 秒（和 aria2c 的 `--timeout` 默认值一样）就断开，算一次网络错误，隔 2 秒从停住的地方接着要；有进展就重新数次数，连着 5 次没进展才报「网络不稳定，连接超时了」。
  （1.0 合并对象存储时加的：之前只有 15 秒的连接超时，碰上这样的服务器任务会一直停在「下载中」。录电台流的那一路没有加，它本来就是一个连接一直开着。）
- **界面不调桌面端才有的命令**（1.0 第 3 阶段 D）：`captae-api` 的 `ELSEWHERE` 那 61 条在服务器上是 403，网页版的界面一条都不该发出来（`remote_*` 四条是「设置 › 手机」的，归手机配这台服务器那一块）。各处换成了什么：
  粘贴（`read_clipboard`）走浏览器的剪贴板接口，读不了就是空的；「在访达中显示」（`reveal`）是「下载到这台设备」，先 HEAD 一次，文件夹和已经不在的说明下载不了；
  失败时的「换保存位置」（`choose_save_dir`）去「设置 › 保存位置」；预设的「移动到指定文件夹」不给选文件夹（`pick_folder`），新步骤里不出这一项；
  要登录、要验证的任务（`login_open`）去「设置 › 已登录的网站」；换一段声音（`pick_audio_file`）是上传；不问 `agent_info`、`mcp_*`、`app_update_*`、`clip_check`、`site_project_dir`。
  复刻的整站：存了定格版的给「在新标签页打开定格版」（`/files` 的沙盒）和「把定格版下载到这台设备」；回放和 AI 复刻的工程不出现（`site_open`、`site_open_project`）：
  回放是把录下的原网站的脚本放出来运行，挂在服务器自己的地址下面等于让别人的脚本拿着主人的登录去调接口，要单独一个源（另一个端口或子域名）才行，1.0 没做。
  核对的办法是把每一页、每个菜单、每个弹窗点一遍，看服务器日志里有没有「拒绝了 web 入口调用」（`work/1.0/p3/d/scripts/walk.mjs`）。
- **能不能放怎么用**：取一页列表时没看过编码的素材不带 `play`，界面选中它时补问一次 `library_get`（`web/playable.ts`），问到以前不给播放按钮；
  右栏的小预览和放大后的预览都先看这个结论，放不了的写是画面还是声音、什么编码，给「下载到这台设备」「转一份能放的」（转成 MP4）。

### 17.6 界面怎么接上

- `apps/desktop/src/web/bridge.ts`：和 `lib/bridge.ts` 导出一样的东西，`invoke` 走 `POST /api/<命令>`（失败 reject 成那一句话），事件走一条 WebSocket（开合的时机在 `web/events.ts`、`link.ts`：标签页看不见时断开），
  文件是 `/files?p=…`，401 时整页重新打开（服务器给登录页）。每次连上事件连接都重新调一次 `boot`、拿快照里的 `tasks` 对一遍后台任务；
  时间长的命令的请求被代理掐断时不马上算失败，跟着后台任务等结果（`web/longcall.ts`）。两样都见 9.3。
- `npm run build:web`（`vite.web.config.ts`）：把所有落到 `lib/bridge.ts` 的引用换成 `web/bridge.ts`，`@tauri-apps/api` 换成空实现。出两份互不相干的产物：
  `dist-web/`（主界面，登录过才给）和 `dist-web/_login/`（登录前的几页，入口 `web/first/entry.tsx`，不引用主界面的文件）。产物放目录里，服务器用 `CAPTAE_WEB_DIR` 指过去（镜像里是 `/opt/captae/web`）；
  没有编进程序：界面改了不用重编 Rust，镜像里本来就是分开的两层。桌面端的 `npm run build`、`build:mock` 不经过这个配置。
- 演示参数（`&st=`、`&web=` 这些）只在演示构建里认（`web/env.ts` 的 `MOCK`），网页版的正式构建里是常量。

### 17.7 镜像和部署（`deploy/`）

给部署的人看的说明是 `docs/DEPLOY.md`（中文）和 `docs/DEPLOY.en.md`（英文），界面里指向它的链接用的是文档里写死的锚点（`<a id="…">`：`reverse-proxy`、`cloudflare-tunnel`、`tailscale`、`speech-to-text`）。

**两种变体**（`deploy/docker/Dockerfile` 的 `--build-arg VARIANT=`），amd64、arm64 两个架构：

| | `default` | `full` |
|---|---|---|
| 有什么 | 下载、播放、转换、剪辑、网站字幕、烧录字幕（带中日韩字体） | 另有语音转文字和搜画面 |
| 多出来的层 | | Debian 的 Python 3.11；`/opt/captae/venv`（faster-whisper 等 23 个包，版本和校验值钉在 `requirements-full.txt`，`pip install --require-hashes`）；ONNX Runtime 的动态库 |
| 下载（压缩后） | amd64 236 MB、arm64 227 MB | amd64 383 MB、arm64 342 MB |
| 装好 | amd64 564 MB、arm64 528 MB | amd64 1042 MB、arm64 874 MB |

`full` 前面的层和 `default` 是同一份。各层（arm64 / amd64，MB）：Debian 12 108 / 86，apt（tini、证书、fontconfig、DejaVu）15，Noto Sans CJK 19.5，外部程序 352 / 408
（ffmpeg 共用库版 148 / 192、yt-dlp 97 / 95、deno 82 / 92、aria2c 11），服务器程序 24 / 27，界面 4.6，许可证 4.6；`full` 另有 Python 43 / 41、虚拟环境 276 / 402、ONNX Runtime 27 / 35。

各段：界面（跑在构建机的架构上）、服务器程序（跑在构建机的架构上，目标架构不一样时交叉编）、外部程序（跑在目标架构上，执行 `scripts/fetch-sidecars-linux.sh`，
`CAPTAE_SIDECARS_ONLY=1` 不编命令行：yt-dlp 验官方签名、deno、BtbN 的 ffmpeg、从源码编的 aria2）、字体、`full` 多出来的、运行（Debian 12、`tini`、uid 10001、数据在 `/data`、
健康检查是 `captae-server healthcheck`）。构建上下文是仓库根目录（`Dockerfile.dockerignore`）。几处要知道为什么的：

- **健康检查按实际监听的地址问**（`main.rs`）：`CAPTAE_LISTEN` 是所有地址（`0.0.0.0`、`::`）时问本机回环（`::` 的回环 IPv6 不通再问一次 IPv4），写了具体地址（`192.168.1.5:8787`）就问那一个。
  一律问 127.0.0.1 的话，监听具体地址时服务好好的，容器却一直显示 unhealthy。
- **ffmpeg 用共用库的构建**（`CAPTAE_SIDECARS_FFMPEG=shared`）：BtbN 同一次构建的 `gpl-shared`，同一个 FFmpeg 提交、同一组依赖库和 configure 参数，只是两个程序共用七个 `libav*.so`。
  静态的两个程序各 126 MB（arm64），共用库版一共 148 MB，省 100 MB 上下；功能一样（脚本照旧检查 `subtitles` 滤镜，容器里实测过转换、导出、拼接、烧录）。
  两个程序的 RPATH 是 `$ORIGIN/../lib`，所以 `bin/`、`lib/` 两层原样放在 `/opt/captae/ffmpeg-shared/`，`/opt/captae/ffmpeg`、`ffprobe` 是指过去的链接。桌面端的安装包照旧用静态的。
- **中日韩字体**：Debian 12 的 `fonts-noto-cjk` 整包 91 MB，只取 `NotoSansCJK-Regular.ttc` 一个文件（19.5 MB，一个文件里简、繁、港、日、韩五种字形，校验值写死）和包里的字体配置。
  核心库烧录时按文字指定 Noto Sans CJK SC / JP / KR（6.x），粗体由 libass 加粗。
- **服务器程序开核心库的 `vision` 特性**（`crates/captae-server/Cargo.toml`）：Linux 上 ONNX Runtime 是运行时加载的动态库，`default` 里没有那个库，`frame_index_status` 的 `available` 是 false，
  界面上「搜索」一组不出现；`full` 里库在 `/opt/captae/`（`vision/runtime.rs` 在附带程序的目录里找得到）。画面索引在服务器上默认关。
- **语音转文字的 Python**：虚拟环境建在运行时的同一个路径上。`/opt/captae/python3` 是一个转到 `venv/bin/python3` 的小脚本（核心库先在附带程序的目录里按名字找 `python3`；
  放链接不行，Python 按启动它的路径找 `pyvenv.cfg`）。`server_status` 的 `whisper` 就是问它 `import faster_whisper` 成不成。onnxruntime 的 wheel 里自带的那份库和搜画面用的逐字节相同，换成了链接。
- **`MALLOC_MMAP_THRESHOLD_=1048576`**：不设的话算恢复码、访问密码的哈希（argon2id，一次 19 MiB）用过的内存被 glibc 留在进程里，
  实测首次设置以后服务器从 4 MB 涨到 140 MB 不再降，256 MB 的机器上接着下一条 YouTube 整个容器被系统杀掉。设了以后首次设置完是 4 MB。
  **程序自己也定了同一个阈值**（`captae-server` 的 `main.rs` 一开头 `mallopt(M_MMAP_THRESHOLD, 1 MiB)`，只在 Linux 的 glibc 上）：不用镜像直接跑程序的人一样不涨。
  实测启动时去掉这个环境变量：首次设置以后改前 139 MiB，改后 6 MiB。环境变量留着，子进程（yt-dlp、ffmpeg）跟着用。
- **内存小时 ffmpeg 少开线程**（核心库 `ffmpeg.rs` 的 `thread_cap`，只在 Linux 上看）：x264 和解码器按核数开线程，每个线程都要自己的帧缓冲。
  能用的内存取 cgroup 的上限和整机内存里小的那个：不到 512 MiB 时 `-threads 1`，不到 1 GiB 时 `-threads 2`（解码、滤镜、编码都限），再大不管。高级模式的额外参数里自己写了 `-threads` 的以它为准。
  实测看得见 18 个核的容器里给 720p 烧录字幕：384 MB 改前 ffmpeg 被系统杀掉，改后 4.3 秒做完、全程没有进程被杀；256 MB 改后烧录也做完了（5.2 秒），但下载那一段里有子进程被系统杀过一次（任务都完成了，没查是哪一个）。文档写的仍然是留 512 MB 以上。
- **缓存目录**（`XDG_CACHE_HOME`、`DENO_DIR`）放在 `/tmp/captae-cache`：用 `--user` 换了用户（挂 NAS 的目录时）yt-dlp、deno、fontconfig 也有地方写。

**构建**：`deploy/docker/build.sh` 一条命令出两个架构、两种变体（本机用时一个架构一个标签；`--push` 出多架构的清单；`--push --digests` 加 `--merge` 给一个架构一台机器的构建用）。
发版用 `.github/workflows/server-image.yml`（只能手动运行，两个架构各在自己架构的机器上构建，发到 `ghcr.io/<仓库主人>/captae-server`，标签 `<版本>`、`<版本>-full`、`latest`、`full`）。
**发版的顺序是先发镜像、再发桌面端的 `latest.json`**：服务器查新版读的是那份清单（17.5），镜像还没发就会提示一个拉不到的新版。
镜像里别人的东西和许可证见 `licenses/server-image.md`；`full` 的 Python 包清单由 `deploy/docker/gen-full-licenses.py` 生成。

**部署用的文件**：`deploy/docker/compose.yaml`（默认只在本机开端口）和 `deploy/docker/examples/` 四份（Caddy 自动签证书、Cloudflare Tunnel、Tailscale、出口代理）。
出口代理那一份是威胁模型里「下载工具自己跟的跳转拦不住」的兜底：`captae` 只接在 `internal: true` 的网络上，出口全走一个不放行内网地址的 squid，另有一个小转发替它对外开端口。
`deploy/railway/railway.ts` 是 Railway 的项目定义（它的 Infrastructure as Code；`railway.json` 那一套 Railway 已经弃用）：一个服务、一个挂在 `/data` 的卷、三个变量。
Railway 的卷按 root 挂进来，所以要 `RAILWAY_RUN_UID=0`（容器里用 root 跑）；对外地址认 `RAILWAY_PUBLIC_DOMAIN`，要了域名以后的下一次部署才有；带卷的服务重新部署时旧的先停、新的再起，中间几秒是 502。

### 17.8 测试

`cargo test -p captae-server`：认领码的五种情况、会话和退出、不带会话一律 401、Origin（POST 和 WebSocket）、限速、恢复码只用一次、访问密码只在开着时有、对外地址是 IP 时能启动、
数据目录写不了时的说明、设备令牌的范围和吊销、cookies.txt 的解析和上限、cookies 不出现在回应和日志里、上传的上限 / 取消 / 文件名、沙盒头、越界路径、网页版才有的命令、能不能放；
`tests/signal.rs` 起真的程序，开着事件连接和一个子进程发 SIGTERM，3 秒内退出；
`tests/resume.rs` 起真的程序，直链下到一半 SIGTERM，再起来自己下完、文件逐字节一样，SIGKILL 以后暂停着、点继续下完（要 ffprobe 和 1.37 以上的 aria2c，没有就跳过）。给人看的句子跟着语言变，断言按状态码和代码写。
通行密钥的注册和登录要认证器，在容器里的浏览器脚本里做（虚拟认证器，脚本和结果不在仓库里）。
对象存储和状态进库（B 块加的）：核心库 `state::tests`（状态在库里、旧文件只搬一次、旧版的密钥、桌面端照旧是文件）、`storage::tests`（对着本机的假 S3 `storage/fake.rs`：传上去再删本地的、
传不成留着本地那一份、分段传到一半断了接着传、那边的分段上传没了从头传、取回临时盘再清、临时盘不够、经网关、对账、后台补传）、`storage::s3::tests`（签名对着 AWS 文档里的例子）；
服务器的 `storage_env_is_checked_at_startup`、`object_storage_gives_timed_urls_and_keeps_the_sandbox`、`gateway_storage_redirects_within_the_same_origin`、`uploads_move_on_to_object_storage`、
`state_lives_in_the_library_not_in_files`、`busy_is_only_for_the_one_holding_the_key`。假 S3 只在测试里编进来（核心库的 `fake-s3` 特性，服务器的 dev-dependencies 打开）。
手机（E 块加的，17.11）：`phones_pair_with_a_one_time_value_and_stay_in_their_lane`（配对值没开 / 猜错 / 限速 / 用过 / 过期各自的回应，手机的令牌到不了 `/api`、`/ext`、`/files`、`/events`、`/upload`、界面，
反过来会话和插件的令牌到不了 `/v1`，白名单以外一律 403，加任务带了不许带的字段整个拒掉，开关关着是 503，断开以后 401，重启以后还在）、
`a_phone_client_talks_to_the_server_over_https`（拿手机那头真的客户端经 https 连：配对、调接口、取文件、实时事件、关开关、断开；证书不认、不是 Captae、连不上各自的错误代码）、
`phones_are_sent_to_the_timed_url_when_files_live_in_object_storage`。https 用的是 `captae-remote` 的 `testing`（测试现造的根证书，特性 `test-roots`，只在 dev-dependencies 里开）。

### 17.9 存到哪：本地卷和对象存储（`crates/captae-core/src/storage/`）

1.0 第 3 阶段 B 块加。下完的文件放在哪有两种：**本地卷**（桌面端、手机端、Docker、Railway，这个模块什么都不做）和 **S3 兼容的对象存储**（R2、B2、MinIO……，服务器模式下由 `CAPTAE_S3_*` 打开）。
对象存储下，下载、合并、转换、剪辑照旧在本地盘上做（这时它只是临时盘），做完**传上去、核对过大小、再删本地的**。这套给磁盘是临时的平台（Cloudflare Containers）用，小硬盘的 VPS 配 B2 / R2 也能用。

素材库里记的路径不变（`/data/Movies/a.mp4`），对象的键由路径算（`storage::key_of`）：保存位置下面的是 `files/Movies/…`、`files/Music/…`、`files/Pictures/…`、`files/Documents/…`，缩略图是 `thumbs/…`；
别处的（库、设置、临时目录）、带 `..` 的不是对象。所以两种存法用的是同一个库，别的代码看到的还是路径。

| 事 | 做法 |
|---|---|
| 传上去再删本地的 | `Core::stash(素材)`：文件和封面传上去，`HEAD` 核对大小对得上才记进 `server_objects`、删本地的（封面本地留着当缓存）。比一段大的分段传，每传好一段记进 `server_uploads`；断了、重启了先问对象存储手上有哪几段（问不了的用自己记的），接着传；那边的分段上传没了、文件变了就从头来。每一步失败隔 1、4、10 秒再试。**传不成本地那一份原样留着**，后台每 5 分钟补传。传文件的请求不用 reqwest 的读超时：它从请求发出就开始走、发请求体时不重置，而响应头要等整段发完才回来，上行低于 2.2 Mbps 时一段 32 MiB 每次都在 120 秒整被掐断、永远传不上去；改成看多久一个字节都没送出去（120 秒，`s3.rs` 的 `send_file`）。「正在传」的计数是一个守卫（`Uploading`，丢掉时减一）：传到一半任务被暂停、取消时那个 future 是直接被丢掉的，写成前后两行加减的话计数回不来，服务器一直算在忙、按用量计费的平台上实例不睡 |
| 取新文件名 | 「这个名字有没有人用」（`util::taken`，`unique_path` 和各处取名都问它）除了看盘上，库里记着这个路径在对象存储里也算（`Storage::claim_names` 登记的问法，只管保存位置下面的）。只看盘上的话，文件传完本地那份就删了，同名的第二个下载、上传、转换会写到同一个路径：入库是更新原来那一行、再传是覆盖原来那个对象，第一条素材的内容就没了。yt-dlp 的文件名是它自己定的、只看盘上：落在别的素材用着的路径上时入库前改名（`settle_name`；记着的大小和这个文件一样的不动，那是同一个任务把同一个文件又下了一遍） |
| 传的时候看得到 | 下载任务在「完成」之前传：任务是处理中，`storing` 为真，`merge` 是传的百分比，下载行和详情写「正在传到对象存储」。停在这一步的任务（被暂停、服务器重启）继续时只接着传，不重新下一遍（文件已经入了库；重下的话直链、M3U8 整个再下一次，素材库里多出一条「x (2).mp4」）。转换、剪辑的产物和上传的文件入库以后放到后台传（`stash_later`），是一个种类叫 `store` 的后台任务；上传卡里那一行接着走它的进度 |
| 「文件在不在」 | 素材的 `exists` = 本地有，或者 `server_objects` 里有（`library.rs` 里一处）。不在每次列素材时去问对象存储；启动时在后台和桶里实际有的对一遍（`storage_reconcile`）：桶里没了的去掉记录，本地多留的一份清掉。列不出来就什么都不动。先读库里记的、再去列桶：反过来的话，列的那几秒里刚传完、刚记进库的对象不在列出来的结果里，会被当成「桶里没有」去掉记录。对账和平时的清理都只删和记着的一样大的本地副本：大小不一样的是另一份内容（还没传上去的新文件），删了就没了 |
| 播放、下载到这台设备 | `Core::file_url`：直接用密钥时是对象存储自己的预签名地址（SigV4，`dl` 时带 `response-content-disposition`）；经网关时问网关要（`GET <网关>/-/sign?bucket=&key=&ttl=[&dl=1]`，回同域的相对地址，记到有效期的一半）。`/files` 回 302 指过去，界面那几处（`fileSrc`、`saveToDevice`、`openInTab`）不用改。直接用密钥时页面的内容安全策略 `media-src` 放行那个源 |
| 存下的网页、能执行的类型 | 不给限时地址：`Core::file_open` 从对象存储读，经服务器转，沙盒头、`nosniff`、按下载给和本地盘时是同一份代码（`files.rs` 的 `guarded`） |
| 要读文件内容的操作 | `Core::hold(路径)` 先取回临时盘（放回原来的路径，修改时间也放回去，按它做的缓存不用重算），回一个把手；拿着的时候不清，都放手以后过 `CAPTAE_SCRATCH_KEEP_SECS` 才清。还没传上去的文件（刚下完、刚上传完，正在传）有人在用时也照样占着：不占的话它一传完本地那份就被删，做到一半的转换、导出（要起好几次 ffmpeg）找不到文件。后台任务（转换、字幕、剪辑、导出，`run_task_as`）开头自动取它那条素材；剪辑「换一段声音」的那段声音、拼接、剪出几句、时间轴的关键帧 / 小图 / 波形各自取；画面索引抽帧前取（`vision/index.rs`），拿到这条素材看完。取之前核对临时盘（要的大小加 256 MB），不够明说要多少、剩多少。「能不能放」不取回：本地那一份删掉之前先看好编码；之后要看的让 ffprobe 直接读对象存储（只读文件头） |
| 删 | `Core::file_delete`：对象、记录、没传完的分段上传 |
| 状态 | `server_status` 的 `storage`：`kind: "s3"`、`provider`、`path` 是桶名、`free` / `total` 是空的、`scratchFree` 是临时盘还剩多少 |

**S3 客户端是自己写的**（`storage/s3.rs`，六百行：SigV4 签名、预签名地址、放 / 取 / 看 / 删 / 列、分段上传），HTTP 用核心库本来就有的 reqwest，**没有加任何依赖**（`Cargo.lock` 没变）。比较过的：
`aws-sdk-s3`（Apache-2.0，要带进 aws-smithy 一整套运行时，几十个包）；`object_store`（Apache-2.0 / MIT，为数据处理那一类项目做的，依赖多）；`rust-s3`（MIT，自带一套凭据和 HTTP 的抽象）；
`rusty-s3`（BSD-2-Clause，只管签名和拼请求，最接近要的，但还要带进 `jiff`、`instant-xml` 这几个）。许可证都过得了 `deny.toml` 的白名单；没用是因为要的只有这几个请求，
签名一百来行，对着 AWS 文档里的三个例子核对过（`s3.rs` 的测试），真的实现在容器里用 MinIO 测。没有把这几个库真的编进来量体积。
没做的：带尾部校验的分块上传（不需要）、服务端加密的头、除了 `auto` / 固定区域以外的区域探测。

**两种访问办法**：直接用密钥（通用）；经网关（`CAPTAE_S3_GATEWAY`）：请求不签名，进程里没有密钥，网关自己用别的办法读写（Cloudflare 上是 R2 绑定）。网关要认的就是上面那几种 S3 请求加一个 `/-/sign`；
「这次分段上传已经有哪几段」可以回 501（R2 绑定问不了），那时用自己记的段。

**没管到的**：复刻的整站（素材是一个文件夹）不传，留在本地盘上，磁盘是临时的平台上它留不住；字幕、文字稿这些旁边的文件也不传（逐句字幕在库里）；胶片条、波形的缓存不传（取回文件以后重算）。


### 17.10 Cloudflare Containers（`deploy/cloudflare/`）

1.0 第 3 阶段 B 块加。Cloudflare 的容器按运行时间计费、没人用就休眠，**磁盘是临时的**（睡了再醒是镜像里的全新磁盘）。所以：文件存 R2（17.9，经网关），
素材库用 Litestream 持续复制到 R2、启动时取回，全部状态都在库里（17.4）。做法是验证 S6 定的，这里是正式的写法；下面的数字是 2026-12-04 在真的账号上量的（standard-1，出口在美国）。

```
浏览器 ──> Worker ──┬─ /r2/media/<键>?exp=&sig=   限时地址：验签后直接从 R2 给。不经过 Durable Object，不叫醒容器
                    ├─ /internal/*                404（容器的内部入口不给外面）
                    └─ 别的 ──> Durable Object ──> 容器里的 captae-server
容器 ──> http://s3.captae/<桶>/<键>               S3 网关（R2 绑定）。Litestream 和「存到哪」用它，容器里没有任何密钥
容器 ──> http://s3.captae/-/sign                  要一个限时地址
容器 ──> http://db-restore.captae/…               同一个网关的只读版本，启动时取回库用
容器 ──> http://wake.captae/busy                  容器自己从闲变成忙时叫一声
定时触发（每 15 分钟）                             看 R2 里记的「最早到期的订阅什么时候到期」，到了才叫醒容器
```

| 文件 | 里面是什么 |
|---|---|
| `src/index.ts` | Worker、Durable Object `CaptaeContainer`（只有一个，名字 `main`）、网关 `R2Gateway`、`Wake` |
| `wrangler.jsonc` | 配置：容器（`durable_object` 调度策略）、R2 桶、机型和休眠时间两个变量、定时触发 |
| `Dockerfile` | `FROM <服务器镜像>`（构建参数 `BASE_IMAGE`）加 Litestream 0.5.19（官方二进制，`ADD --checksum` 核对）和下面两个文件。不编译任何东西 |
| `entrypoint.sh`、`litestream.yml` | 取回库 → `exec litestream replicate -exec captae-server` |

**请求**：Durable Object 把请求原样转进容器（WebSocket、带 Range 的都一样），主机名不动，`X-Forwarded-Proto` 写协议、`X-Forwarded-For` 写 Cloudflare 给的来源地址，外面带来的这两个头和内部口令的头换掉；
容器里 `CAPTAE_TRUST_PROXY=1`。对外地址不写死，服务器按 Host 判断：`workers.dev` 的和以后换的自己的域名都认（要固定就设 `CAPTAE_ORIGIN`）。通行密钥绑在注册时的域名上，换了域名用恢复码进来再加一把
（界面在「设置 › 通行密钥」里、部署在 Cloudflare 时写了这一句）。

**R2 里的东西**（一个桶）：`media/files/…`、`media/thumbs/…`（素材和封面）、`db/library/…`（Litestream 的复制）、`_captae/url-signing-key`、`_captae/next-due`。网关只认 `media`、`db` 两个「桶」（其实是前缀），
做了 Put / Get（带 Range）/ Head / Delete / ListObjectsV2 / DeleteObjects 和分段上传；ListParts 回 501（R2 绑定问不了），带尾部校验的分块上传回 501。不验签名：只有容器经出站拦截够得着它。

**限时地址**：`/r2/media/<键>?exp=<到期的秒>&sig=<HMAC-SHA256(键 + 换行 + exp)>[&dl=1]`。签名密钥是 Worker 第一次用时生成、存在 R2 里的（部署时不用填任何密钥），容器拿不到；
只认 `media/files/`、`media/thumbs/` 下面的键。认得出的媒体类型按类型给，认不出的按下载给再套沙盒（服务器本来就不给能执行的类型签地址，这是第二道）。实例睡着时照样取得到，取完实例还是睡着的。

**保活**：有请求进来时定一个 20 秒后的闹钟；闹钟里带着内部口令问容器的 `GET /internal/busy`，忙（在排队和在下的任务、转换 / 字幕 / 导出这些后台任务、浏览器在上传、文件在往 R2 传、在查订阅）就把休眠时间重设、再定下一个闹钟，
闲了就不再定。**没问通不等于闲了**（容器忙着写库时这个接口会慢，超过 3 秒就算没问通）：照忙着算、接着保活、下一轮再问，连着 5 次都问不通才放手。
闹钟是有活在干时才定的，没问通就不再定的话，页面又没开着就没有东西再来问，过了休眠时间容器被停掉，下到一半的任务停在那儿。内部口令是 Durable Object 自己生成、存在自己的存储里、启动容器时经环境变量交给它的。容器自己变忙（订阅到点自动下载）时往 `http://wake.captae/busy` 叫一声，Durable Object 接着问。
界面在标签页看不见时断开事件连接（17.6），所以页面开着不妨碍休眠。

**订阅**：Durable Object 每次问「忙不忙」时顺便拿到最早到期的订阅的到期时间，变了就写进 R2 的 `_captae/next-due`。定时触发只读这个对象：没有订阅、没到期就什么都不做（不碰 Durable Object：碰它算一次活动）；
到期了才叫醒容器、调 `POST /internal/tick` 让它马上查一遍。

**库的复制和取回**：Litestream 每秒把新的改动传一次。启动脚本先 `litestream restore -if-replica-exists`（取不回来就不启动：拿空库起来会把原来的复制接不上），缩略图和素材不取。
S6 量到取回固定占 2.5 秒左右，这次查了：Litestream 取回时要把 10 层目录各列两遍、再列一次代数，二十来个请求一个接一个发，每个都要过一次网关和 R2 的列表。
改法：取回这一步指到只读的 `http://db-restore.captae`，网关把 `db/` 下面整个列一次（就几十个对象），这一次启动里那二十来个请求都从这一份里答（按「哪一次启动」记，下一次启动一定重新列）。
线上各量 3 次：走平常的网关 1263–1818 毫秒，走只读的 420–448 毫秒。

**停止**：平台让实例休眠时发 SIGTERM，之后只有 5 秒左右。tini 把信号给 Litestream（启动脚本是 `exec` 过去的），它先让服务器退出（`CAPTAE_QUIT_MS=1200`，`CAPTAE_DB_REPLICATED=1` 时服务器不自己并预写日志），
再做最后一次同步（`shutdown-sync-timeout: 2s`），然后自己退出。不给信号的硬停会丢最后 1 秒左右写进库的东西。

**量到的**（三轮部署，每轮测完当场删掉；浏览器是容器里的 Chrome for Testing，通行密钥用虚拟认证器）：

| 项 | 数 |
|---|---|
| 休眠再唤醒，数据一致 | 20 次全部一致：不给信号的硬停 8 次、SIGTERM 6 次、等它自己睡 6 次。每次核对素材逐字段一样、停之前写的记号都在、会话和通行密钥还能用、任务条数一样、R2 里的文件取得到 |
| 唤醒到页面能用（那 20 次） | 1430–9679 毫秒，中位 1713。17 次在 2.2 秒以内；慢的 3 次（3.3、8.6、9.7 秒）都是等它自己睡了以后，慢在容器就绪（2.3–7.6 秒，平常 0.7–1.2 秒），不在取回库 |
| 其中取回库 | 444–1414 毫秒，中位 493（库 266–287 KB） |
| 部署后的第一个到容器的请求 | 2.8、9.2、5.2 秒（三次部署各一次） |
| SIGTERM 到容器退出 | 空闲时 37–471 毫秒（13 次）；有一条下载正在进行时 69 毫秒（1 次） |
| 最后一个请求到实例自己停 | 休眠时间设 30 秒：97、108、110、110 秒（看容器最后一次经网关读写 R2 的时间）。设 60 秒：两次都在 300 秒内停了，没量到准数 |
| 一条要下 5 分钟的任务 | 页面看不见、没有任何别的请求，下了 305 秒没被停（休眠时间 30 秒）；下完 102 秒后自己睡了 |
| 睡着时订阅到点 | 定时触发每分钟一次：没到期的那次没碰 Durable Object，到期的那次把容器叫醒（1.1 秒），容器去读了订阅，再打开页面时新的一集在 |
| 下到一半收到 SIGTERM | 叫醒以后那条任务在、是暂停的（下到一半的部分随磁盘没了）；点继续从头下完 |
| 刚写完库就停（写完 0.2 秒后） | SIGTERM 6 次都没丢；硬停 4 次也没丢。本机 `wrangler dev` 里写完 5 毫秒就硬停，3 次都丢了：硬停最多丢最后一次同步（1 秒一次）以后写的 |
| 限时地址在实例睡着时取文件 | 1 MB 一段 815 毫秒，整个 12.9 MB 9.7 秒（从这台电脑取），取完没有新的启动；改签名、过期、换键都是 403 |
| 浏览器上传 90 MB、转存 R2（32 MiB 一段，分三段） | 27.5 秒 |
| `wrangler deploy` | 71、48、27 秒（第一次推镜像的全部分块，后面的有缓存） |

量的时候查到、要知道的两件事：等它自己睡的时候，Durable Object 会先被换出内存，它里面等容器退出的那段代码（`monitor()` 之后的）不一定跑得到，所以不要指望在那里做收尾；
**删掉容器应用和 Worker 以后，正在跑的实例没有马上停**，又活了两分钟左右（到它自己的休眠时间），这期间还在经没退场的 Worker 往 R2 写，所以删部署时要先等它停、或者清空桶以后再看一遍。

**限制**：要 Workers 付费版；`lite` 机型不能用（内存不够），默认 `standard-1`，`basic` 一次下一条够用；单个文件不能比机型剩下的磁盘大（`standard-1` 约 7.4 GB）；
从浏览器上传的文件最多 95 MB（Cloudflare 对一个请求的正文有 100 MB 的上限，容器的 `CAPTAE_UPLOAD_MAX_MB` 默认设成 95）；下载引擎不在容器里自动更新（`CAPTAE_ENGINE_UPDATE=off`，更新留不住），靠换镜像；
复刻的整站不传 R2（17.9）；换了镜像以后正在运行的容器不会马上换，下一次被叫醒时用新的；没有任何管理接口（验证时用的那一层不在仓库里）。

### 17.11 给手机的入口（`phone.rs`，1.0 第 3 阶段 E 块）

iPhone、Android 上的 Captae 配上这台服务器以后，出门在外也能发任务、看素材、边下边播、存到手机（App Store 版的手机自己下不了 YouTube 这类网站，交给服务器）。
手机对服务器说的是它对局域网里的电脑说的**同一套话**（`/v1/*`，`crates/captae-remote`），手机 App 里连电脑和连服务器是同一份代码（`RemoteHub`，第 18.9 节）。

**路由只有一份。** `captae-remote` 多了一个特性 `host`：只有白名单路由和实时事件（`server` = `host` 加自签证书、Bonjour、局域网地址那几样，桌面端照旧开 `server`）。
`Remote::hosted` 建一个不监听、不生成证书、不读写 `<数据目录>/remote/` 的实例，`hosted_router()` 没有配对那三条、也不认人：
服务器的门认过设备令牌以后把 `Phone { id, name }` 放进请求再交过去，没放的一律 401。能做什么就是那份路由列出来的（和 `captae-api` 的 `Lan` 那张表是同一批事），
没列的 403；加任务照旧只认那几个字段（`deny_unknown_fields`），来源记成 `remote:<手机名>`。`/v1/info` 的 `caps` 照实情给（`ops::lan::caps`：搜画面只在现在真的搜得了时才报）。

**`/v1/` 下面的请求在门里就回答完**（`gate` 里一段，直接调 `phone::serve`，不往后面的路由走）：拿着手机的令牌碰不到界面的文件和任何别的处理函数；
`/api/*`、`/ext/*`、`/files`、`/events`、`/upload` 不认这种令牌（401），反过来会话 Cookie 和插件的令牌到不了 `/v1/*`（401）。`/v1/info` 在服务器上也要令牌（不登录的人不用知道这台服务器是哪一版）。

| 事 | 做法 |
|---|---|
| 令牌 | `cpp_` 加 64 位十六进制，库里只存 SHA-256（`server_devices`，`scope = phone`，`name` 是手机名、`os` 是 `ios` / `android`）。内存里和插件的设备是两张表：`ext_devices` 不列手机，`ext_revoke` 管不到手机 |
| 开关 | 「让手机连接这台服务器」，`server_kv` 的 `phones`，**默认关**。关着时不出二维码、`POST /v1/pair` 回 `PAIR_CLOSED`、带着有效令牌的请求回 503（手机那头当成「离线」，令牌留着），连着的实时事件马上断开 |
| 只认 https | `phone_status` 的 `available` 就是「这个请求对应的对外地址是不是 https」。不是时 `reason` 是 `http`，`phone_enable`、`phone_pairing` 都拒掉，界面写明原因、指到部署文档配 https 的那一节。手机那头也只认 https 的地址（`ServerLink::parse`） |
| 配对 | `phone_pairing` 出 `captae://server?u=<对外地址>&c=<配对值>&n=<主机名>`。配对值是 128 位随机数，十分钟有效、用一次就作废，只在内存里（重启了就再出一个）。手机 `POST /v1/pair {code, name, platform}`，回 `{token, device, name, id}` |
| 配对值的几种回应 | 开关关着、没有在显示、用过了：409 `PAIR_CLOSED`；不对：403 `PAIR_WRONG`，记一次失败（`limit.rs` 的 `Gate::Pair`，按来源 15 分钟 5 次就锁、全局 30 次锁 60 秒）；锁着：429 `LOCKED`；对了但过期：410 `PAIR_EXPIRED` |
| 服务器的编号 | `server_kv` 的 `server_id`（随机，第一次配对时生成），在配对的回应里给手机。手机按它认「是不是配对过的那台」：换了域名再扫一次，还是原来那一台 |
| 断开 | `phone_revoke`：删掉库里那一行，令牌马上是 401，连着的实时事件用关闭码 4001 断开（手机那头据此删令牌、显示「要重新配对」）。`CAPTAE_RESET_LOGIN=all` 把手机一起清掉 |
| 页面跟着变 | 配对了、断开了、手机连上 / 断开、开关变了：往页面推 `{"type": "remote"}`（`Api::push`），「设置 › 手机」重新取一次。「连着」= 这台手机现在开着实时事件 |
| 对象存储 | 文件、封面本地没有、在对象存储里时，`/v1/library/{id}/file`、`/thumb` 回 302 指到限时地址（`Core::file_url`，文件按下载给），手机的客户端跟着跳，换了主机时不带令牌；素材的 `hasThumb` 把对象存储里的也算上。「能不能放」让 ffprobe 直接读对象存储（`Core::tool_url`），不把整个文件取回来；换封装前才 `Core::hold`，缓存的名字按库里记的修改时间起（本地那一份清掉前后是同一个名字） |

**为什么没有 6 位数**：局域网里的 6 位数靠的是「错 5 次作废」和「人就在电脑旁边」。公网上谁都能来试，十分钟里一个 6 位数顶不住，所以服务器只有二维码（128 位）。
**为什么只认 https**：令牌和素材不走明文。只有局域网 http 地址（NAS 上用访问密码登录的那种）的服务器现在配不了手机，文档里指到配 https 的几条路（反向代理、Cloudflare Tunnel、Tailscale）。

**没做的**：局域网 http 的服务器配手机（上面那条）；页面上直接点开手机上的 Captae（现在只能扫码或者从相册选截图）；手机的名字在服务器上改不了；
按用量计费的平台上，手机 App 开在前台时一直连着实时事件，实例不会休眠（和页面看得见时一样；App 到后台就断开）。

## 18. 手机端 1.0：电脑上的素材边下边播、剪辑方案、导出（`captae-remote`、`crates/captae-mobile`、`apps/ios`，2026-12-03）

1.0 第 4 阶段。手机 App（iOS；Android 照着接，`crates/captae-mobile/REMOTE.md` 第 13 节）里 1.0 新加的页面连到真数据：电脑上的素材边下边播、逐句字幕、搜台词、分类、只下一段、简单剪辑。
接口一览在 `crates/captae-remote/CLIENT.md` 第 7 节，这里只记为什么这么做。

**1.0 不发手机 App**（2026-12-17 用户定）：代码留在仓库里、照旧能编、测试照旧跑，桌面端和网页版里的入口藏在一个开关后面——
界面是 `apps/desktop/src/lib/phones.ts` 的 `PHONES_ENABLED`（设置 › 手机、网页版上手清单的「给手机配对」、网页版首次设置「好了」那一页的「给手机配对」和 `?open=phone`），
桌面端是 `remote_cmds.rs` 的 `PHONES_ENABLED`：关着时启动不打开「让手机连接这台电脑」（0.5.0 起「设置 › 手机」就露着，有人打开过；入口藏起来以后不能留一个看不见的局域网服务一直开着），
开关的值和配对过的手机都不动，记一行日志。命令照旧登记（16.3 的权限表会数）。网页版的手机入口（17.11）默认就是关的、只能在藏起来的那一组里打开，服务器这边不用改。
手机 App 发布时两个开关一起改成 true，README 和 `docs/DEPLOY.md` 里配手机的段落从推迟的那一次提交之前的版本放回来（两处都留了注释）。

### 18.1 这台电脑会什么（`GET /v1/info` 的 `caps`）

0.5.0 的电脑端对白名单以外的地址回 403、对不认识的参数整个回 400（`deny_unknown_fields`），新 App 不能靠「试一下」来判断。所以电脑报一组能力的名字（`ops::lan::CAPS`，名字在 `captae_remote::proto::cap`）：
`categories`、`cues`、`cues_search`、`section`、`edl`、`timeline`、`export`、`playable`；`frames_search`（画面搜索，`GET /v1/frames/search`）不是固定报的：电脑上现在搜得了时才报（这个程序算得了向量、开关开着、模型下好了、模型自检没说用不了，`ops::lan::caps`），模型没下时手机上「画面」那一组不出现。
用名字不用版本号：以后某一项可以按构建、按设置单独有没有（服务器版默认镜像不带语音转文字那一类），客户端不用背版本表。

手机这头（`RemoteHub`）连上时读一次、记进 `computers.json`，离线也答得出；每条新方法先看能力，电脑没报就不发请求、回错误码 `too_old`。
**界面按能力决定出不出入口**：连着 0.5.0 时没有「剪辑」、没有字幕和分类、没有「只下一段」，搜索只搜标题，播放按扩展名猜。实测见 18.6。

### 18.2 给手机放开了哪几条、怎么不漏路径

| 接口 | 逻辑 | 回去的东西 |
|---|---|---|
| `GET` / `PUT /v1/library/{id}/edl` | `ops::edit::edl_get` / `edl_set`（6.2） | 剪辑方案，只有秒数 |
| `GET /v1/library/{id}/keyframes`、`/waveform` | `ops::edit` 里桌面端在用的同一批 | 秒数、0–1 的峰值 |
| `GET /v1/library/{id}/frame?tier&idx` | `ops::edit` 的时间轴小图，取出来读成字节 | 一张 JPEG（桌面端那条命令回的是缓存文件的路径，不能照搬给手机） |
| `POST /v1/exports`、`GET /v1/exports`、`POST /v1/exports/{任务}/cancel` | `ops::edit::export_edl_as` | 任务的进度和做完以后的素材编号；没有文件路径 |
| `GET /v1/library/{id}/playable`、`POST …/prepare`、`GET …/stream` | `ops::play`（新） | 封装和编码的名字、进度、文件的字节 |
| `POST /v1/jobs` 认 `section` | `ops::lan::add_request_with`（4.9 的只下一段） | 和原来一样 |

- 出错的说明里常带着电脑上的路径（「文件已经不在了：/Users/…」）：给手机之前过一遍 `ops::lan::scrub`，带路径的换成一句不带路径的。
- 导出马上回任务编号、在后台接着做（`export_edl` 拆出 `export_edl_as`，编号由调用方先拿）；进度经实时事件推 `{"type": "export", …}`。
  手机**只看得到、取消得了手机发起的导出**（服务里记着最近 30 个任务编号）：别的后台任务（转换、语音转文字）手机照旧看不到、碰不到。
  取消就是 `Core::cancel_task`：正在写的文件由 `tasks::Partial` 删，拼到一半的临时目录由 `Scratch` 删，素材库不多东西（6.2）。
- 剪辑方案整份读、整份写。手机和桌面端同时改同一条时后写的算数，不做合并（手机停手 500 毫秒存一次，桌面端 400 毫秒）。
- 配对的三个接口（`captae-remote` 的 `server/routes.rs`：`pair`、`pair_start`、`pair_finish`）先看「还在配对」、放了锁以后再拿：这中间配对可能已经没了
  （另一个请求把这一轮作废，或者电脑上关了配对），这时照「没有在配对」回（409 `PAIR_CLOSED`），不当它一定还在。在那里 panic 会把这把锁弄坏，之后「设置 › 手机」里的每个动作都跟着 panic。

### 18.3 电脑上的素材在手机上边下边播（`ops/play.rs`）

手机不带 libmpv，用系统播放器（iOS 的 AVPlayer），认的封装和编码少。播之前先问 `playable`（ffprobe 看封装和编码，不看扩展名）：

- `direct`：按素材编号带 Range 取原文件（0.5.0 就有的 `/file`）。
- `remux`：编码认、封装不认（MKV / TS / FLV 里的 H.264 加 AAC，标成 hev1 的 HEVC）。电脑照搬成一份 MP4（不重新编码，几秒），放在缩略图目录的 `play/<素材>-<修改时间>.mp4`，7 天没人再放就删；手机带 Range 取这一份（`/stream`）。
- `no`：编码就不认（VP9、AV1、10 位 H.264、Opus……），手机上说清楚是哪一样，给「存到手机」。

「换个封装」比较过 HLS 分片（系统播放器的自定义读取给不了 HLS 的媒体分片，得在手机里再起一个本机代理）和边读边写的分段 MP4（写完之前拖不到后面），选了先换好一份：换好以后就是普通的 MP4，拖进度条和直接能放的一样。
结果按「文件路径 + 修改时间」记在内存里（不按素材编号：两个素材库编号会重）。

手机这头不能把地址直接交给系统播放器：令牌和按指纹钉证书都在 Rust 里。iOS 用 `AVAssetResourceLoader`（自定义地址 `captae-media://`，`apps/ios/Captae/Engine/RemoteMedia.swift`），
播放器要哪一段就调 `RemoteHub.remoteMediaRange` 取哪一段；拖进度条就是换一段要。

### 18.4 手机上的剪辑（`apps/ios/Captae/Edit/`、`App/AppModel+Edit.swift`）

- 按字幕删句子、只留几句、恢复的换算**只有核心库那一份**（6.2），经 `captae-mobile` 包成不联网的函数（`edl_cut_lines` 这些），用 `edl_cases.json` 核对。手机上不另写。
- 电脑上的素材：方案存在电脑的素材库里，导出交给电脑（无损 / 精确 × 拼成一条 / 各自导出），结果留在电脑的素材库。
- 这台设备上的素材：方案存在手机自己的素材库（`edls` 表本来就在）；导出用 AVFoundation 直通（`LocalExport.swift`，不带 ffmpeg），只有无损，认 MP4 / MOV / M4V / M4A；
  起点不用吸到关键帧（AVFoundation 用编辑表标明从哪开始放）。精确那一档这台设备上没有，界面上不出现。导完放进手机的素材库，挂在原素材下面、标成片段。
- 导出状态跟着素材走（`AppModel+Edit.swift`）：正开着剪的那条在 `edit.export`，导到一半去剪别的，那条的放在一边（`parkedExports`），进度和结果按素材回写，
  电脑推来的导出事件按「设备 + 任务编号」找是哪条的；回到那条素材的剪辑页，它的进度或者「导出好了」接着显示。只有一份状态的话，A 导出中去剪 B，A 导完时 B 的底栏变成「导出好了」。
- 在逐句字幕上画：横着划一道 = 删掉这一句，圈住几句 = 一起选中（`Edit/Ink.swift` 是纯计算，`scripts/test-ink.sh` 在电脑上用 25 个例子核对；`InkLayer.swift` 是手势）。
  手指和笔同一条规矩，只看位置：横着起笔是笔画，竖着起笔是滚动。门槛：圈 = 收笔离起笔不超过总长的 32% 且绕外框中心半圈以上，或者绕了八成以上；
  划一道 = 上下不超过左右的六成、不超过 1.75 句高、至少 36 点；一句被划到要占它 35% 且 24 点以上。
  这个手势要压过两样东西：列表的滚动，和 iOS 26 起「在内容上往右滑就返回」的系统手势（不拦的话划一道就退回上一页）。所以它不让别的手势挤掉，拖动手势都等它判完；贴着页面边缘 28 点以内起手的让给返回。
- 排布：两块（画面、字幕），iOS 27.1 起是系统的 `ArrangementView`（split），分界对齐折痕。两处不交给它：上下分又没有折痕时上面那块只占画面和控制要的高度；
  又宽又矮（iPhone Duo 外屏横放）时系统的 split 只剩第一块，改用普通的左右分栏。

### 18.5 Live Activity（`apps/ios/CaptaeLive/`、`Captae/Live/`）

有任务在下（手机自己下的、发到电脑的都算）就开着，都下完、都停了就结束；系统设置里关了实时活动时什么都不做。**没有推送服务器**：只有 App 活着的时候更新，
被挂起以后停在最后一次的样子，两分钟后系统标成过期，这时环和百分比变灰、锁屏那一块改说「打开 Captae 看最新进度」。
iPhone Duo 上灵动岛沿侧边竖着放，compact 的两半一上一下；模拟器上量到整块 37 点宽（展开横放 79 点高，合上 121 点高），每半格里放得下的不到 20 点，所以环和百分比都写成「最大这么大，不够就缩」。

### 18.6 新旧搭配实测过的

新 App 连真的 0.5.0 电脑端（`git archive v0.5.0` 编的藏着窗口的开发版）：配对、看素材库、播放、存到手机、搜标题、发任务照常；「剪辑」、字幕、分类、「只下一段」不出现；电脑端的调试日志里没有一次「请求不对」。
旧 App 连新电脑端：协议版本还是 1，旧的地址和字段一个没改。

### 18.7 没做的

- 配对自己的服务器：1.0 第 3 阶段 E 块做了，见 18.9。
- 画面搜索两头在合并时对上了（`ops::lan::frames_search`、`captae-remote` 的 `/v1/frames/search`，回去的东西里没有路径和小图，小图按「素材 + 第几秒」走时间轴的那条取），有接口的测试；**手机上真的搜一次画面还没做过**（要电脑上有模型和索引）。图片素材的命中在手机上垫的是封面、时间写 0:00。能力是连上时读的：手机连着的时候电脑才下好模型，要重连才出现。
- Android 的剪辑页（时间轴、逐句剪、导出）、平板和折叠屏的大屏布局、本机素材的导出。Android 这一版做了什么见 18.8。

### 18.8 Android 跟上这套协议（`apps/android`，手机竖屏，2026-12-04）

接的是同一份绑定（`RemoteHub`），没有改绑定和协议。做了：能力开关、素材详情里播放、逐句字幕、搜台词和「画面相近的」、素材库的分类和排序、输入卡的「只下一段」。没有剪辑页，素材详情里没有「剪辑」的入口。

- **能力**（`core/RemoteRuntime.kt` 的 `can`）：连上以后 `setEditListener`，`onCapabilities` 来了界面重画。每个 1.0 的入口先问 `hasCapability`：
  分类那一颗（`categories`）、字幕那一块（`cues`）、搜索里台词和画面两组以及搜索框里的提示（`cues_search`、`frames_search`）、格式菜单里的「只下一段」（`section`）、播放前问封装和编码（`playable`）、
  画面命中的小图（`timeline`）。电脑端是 0.5.0 时这些都不出现，实测电脑端的调试日志里没有被拒的请求。
- **播放器是 Media3（ExoPlayer）**，只带 `media3-exoplayer` 一个模块（它带着 common、datasource、decoder、extractor、container、database 和 Guava；不带 `media3-ui`，控制条是自己画的；不带 HLS / DASH）。
  整个 App 一个播放器（`play/Stage.kt`）。电脑上的素材经 `play/RemoteMediaDataSource.kt`（Media3 的 `DataSource`）一段段调 `remoteMediaRange`，头一块 256 KB、之后 1 MB，
  拖进度条就是播放器换个位置重新 open；令牌和钉证书照旧在 Rust 里。这台手机上的素材放存进系统相册的那一份。
- **哪些直接放**（`play/PlayRules.kt`，`app/src/test` 里有例子）。电脑端的 `playable` 是按 iOS 判断的，同时带着封装和编码的名字；Android 按 Media3 自己的能力重判一遍：
  - 封装：MP4 / MOV、Matroska / WebM、Ogg、WAV、FLAC、MP3、ADTS AAC 直接取原文件放（Media3 有对应的 Extractor、拖得动）。所以 **MKV 里的 H.264 加 AAC 在 iOS 上要等电脑换封装，在 Android 上直接放**；
    WebM 里的 VP9、MKV 里的 AV1 加 Opus 这些 iOS 放不了的，Android 也直接放。
  - FLV（Media3 文档写明不能拖）、MPEG-TS / PS、AVI（能放，但隔着网络拖要按时间戳二分着找）：电脑肯换封装时（编码 iOS 也认）等它换好、取那份 MP4；电脑不肯换时 TS / PS / AVI 直接放原文件，FLV 说放不了。
  - 编码：问系统有没有这种类型的解码器（`MediaCodecList`），不写死一张表；没有的（ProRes、ALAC……）说明是画面还是声音的哪种编码，给「存到手机」。
    一个例外：电脑说 H.264 / HEVC 的画面不行，那只可能是像素格式（10 位的 H.264 这类），MediaCodec 只按类型答「有」，这种信电脑的。
  - 电脑端太旧（问不了）时按扩展名试：MP4、MOV、M4V、M4A、MP3、AAC、WAV、MKV、WEBM、OGG、OPUS、FLAC。
- **电脑端换封装的写法不用改**：换出来的 MP4 实测是 `ftyp → moov → free → mdat`（`+faststart`，`moov` 在文件头，不是分段式），Media3 按 Range 拖动只靠文件头里的索引，拖得动。
- **解码器卡住时换软解**（`Stage.watch`）。ffmpeg 封的 MKV 会把「非 IDR 的 I 帧」也标成关键帧、写进索引（MP4 的同步帧表里只有 IDR），Media3 拖动时会从这种帧起解。
  Android 17 模拟器的硬解（`c2.goldfish.h264.decoder`）从它起解时收下十几帧就不吐也不收，一直转圈；同一个落点换成系统的软解（`c2.android.avc.decoder`）一秒多就出画面。
  所以：在等画面、后面至少 1.5 秒的数据已经在手里、解码器 5 秒一帧都没出，就把这一条换成软解从原位置重新起，一条只换一次。真机的硬解有没有同样的毛病没有验证过。
- **界面**：画面是一个 `SurfaceView`，玻璃采不到它，所以控制条是画面上不带玻璃的一层（半透明深色圆、底下一条暗角）：退 10 秒、播放 / 暂停、进 10 秒，下面是时间和进度条。
  预览钉在页面上面，下面的内容滚动；播放时字幕提到最上面，正在说的一句标出来、列表跟着走（手指刚动过列表的 4 秒里不跟）。到后台就暂停，没有后台播放和通知栏的控制。
- **动效**（数值照 `docs/MOTION.md`，o「播放器」和 4.1 手机端）：控制条出现和收起只动透明度，进 150ms、退 120ms，`ease`；暂停着、正在拖、点过画面以后的 3 秒里、读屏开着时显示。
  播放 ↔ 暂停是图标互换 100ms。进度条 1:1 跟手、松手不带惯性，拖的时候圆点大一点（160ms ease-out-quad）。封面换成画面是第一帧出来时 200ms 淡出。等数据超过 300ms 才出转圈，状态文字用扫光不用转圈。
  跟着字幕滚是弹簧 0.3s 不回弹。「只下一段」那一行展开 270ms、收起 200ms（`--ease-height`）。筛选、排序、搜索结果跟着打字变的都不做动画。系统「移除动画」时照系统直接到位，扫光和转圈停住。
- **锁竖屏，配置变化自己接**（清单里 `screenOrientation="portrait"` 和 `configChanges`）：转屏、换深浅色、字号、语言都不重建 Activity，重建会丢掉界面状态（停在哪一页、开着哪张面板）。
  字号、深浅色靠 Compose 重组。**语言光靠重组不够**（`Str.get` 取的字不读配置，调它的那一段不会重画），所以语言一变 `AppState` 留着、整棵界面按 `key(语言)` 重新组合一遍，
  素材库也重读（素材上的时间是按当时的语言写好的）；核心库的语言跟着换（`CaptaeRuntime.syncLanguage()`，已经生成的说法不变）。
- **分享进来的链接只处理一次**（`MainActivity.kt` 的 `apply`）。系统会把建 Activity 时的那个 intent 原样再给一遍，三种情况算重放、不再弹分享卡片：Activity 是带着存下的状态重建的；
  intent 带着 `FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY`；进程是在前台没的（闪退、装了新版），系统没来得及存状态，前两样记号都没有。第三种靠自己记：
  处理「建 Activity 时带来的分享」时把任务编号和链接的散列记进 `ui` 偏好设置，同一个任务里再建 Activity 又拿到它就是重放，Activity 正常结束时清掉。
  运行中新来的分享每次都是新的；不是分享的 intent（点图标、点通知回来）不重置界面。
- **下载通知一秒最多发一次**（`core/DownloadService.kt`）：进度最快一秒一次，状态变化马上发，最后一次一定发出去；「都不在下了」等 400 毫秒再认（事件是一个个异步来的）。
  量到 App 在后台时 10 秒里来了 38 次事件、发了 9 次通知。进程被回收后点通知上的「全部继续」、冷启动时分享进来，都先等核心建好（`CaptaeRuntime.awaitReady()`），不当成没有任务。
- **电脑上的素材，长按菜单里没有「分享」「删除」**，只有「分享链接」「存到手机」：那两样按编号动的是手机自己的素材库，手机和每台电脑的编号各自从 1 起、会撞号
  （长按电脑上的素材点删除，删掉的是手机上同编号的那条）。打开、分享、显示文件、删除遇到电脑上的素材直接返回；「存到手机」只认素材所在的那台，找不到不退到最近用过的那台。
  任务同理，按「在哪、哪台设备、编号」一起认（`DownloadItem.sameJob`）：配了两台电脑时任务详情不落到另一台同编号的任务上。
- **演示数据只编进 debug 包**：`DemoData`、启动参数的对照表和演示剧照在 `app/src/debug`，release 用 `app/src/release` 里同名的空对象，包里没有演示用的标题和图。
- **系统字号调大、译文变长时的版式**（1.0 第 5 阶段 E2；实拍到系统设置里最大的 2.0 倍、8 种语言）。先定谁让位：标题、电脑名可以省略，按钮上的字和状态不截。同一类位置用同一种解法，都在 `:glass` 里：
  - 栏里的标题（导航栏的小标题、面板的标题栏、顶上的设备标题）用 `BarTitle`：栏高是定死的，字号的倍数封顶 1.35（`BarFontScaleCap`，iOS 的导航栏标题同样不跟着辅助功能字号放大），一行放不下再缩到八成，最后才省略。下载条收起成一行时、配对码的格子也按这个上限（`cappedDensity()`）。
  - 一行的状态字用 `FitText`：给几种说法，从完整的排到最短的，用放得下的第一种，都放不下时最后一种换行。下载条的三句（进行中、已暂停、空着）各有一个短说法（`bar_running_short` / `bar_running_compact`、`job_paused`、`bar_idle_short`）；读屏读的一直是完整的那一句。
  - 并排的按钮：等宽的几格用 `EqualGrid`（一排放不下折成两列，再不行一列：清晰度那一条、素材详情的四个方块）；不等宽的用 `FlowRow`（任务详情的「暂停 / 取消下载」、素材库的排序和分类）；输入卡的两颗胶囊用 `ChipPair`（一行放得下就一行，去向那一颗是电脑名、可以省略，再不行上下排）。
  - 一句话加右边一颗按钮（`StatusLine`、任务详情里选清晰度那一排）：那一句在剩下的宽度里要折到两行以上时，按钮换到下面一行、靠右（`TrailingAction`；任务卡上「3 秒后自动用 2160p · 马上开始」、排队、播放列表那几行，素材详情「正在存到手机」那一条也是它）。
  - 设置的一行（`GroupedRow`）：右边的值占过半、或者标题要折到两行以上时，值换到标题下面。分段控件（`Segmented`）先平分，有哪一格的字放不下就照字宽分，总宽也不够才按比例省略。
  - 按钮（`PrimaryButton`、`SecondaryButton`、对话框的按钮）最多三行、居中，圆角定死，不截字；菜单项最多三行，菜单的宽度跟着字号放大（250dp 到 350dp）。
  - 素材库在字号 1.5 倍以上时一列（两列时标题只剩五六个字），标题两行。
  常规字号的简体中文、英文改前改后逐张比过，变了的在 `work/1.0/p5/e2/RESULT.md` 里逐张说明。
- **从右往左的系统语言**：清单里 `android:supportsRtl="false"`。界面只有 8 种从左往右的语言，系统语言是阿拉伯语、希伯来语时显示的是英文，版式不该镜像。Compose 的排版方向起先取自 `Configuration.getLayoutDirection()`，
  之后跟着 `AndroidComposeView.onRtlPropertiesChanged`（View 解析出来的方向）走；应用声明不支持从右往左时 View 一律解析成从左往右（`ui-android 1.12.0` 里核对过，ar-EG 下实拍过）。状态栏是系统的，照旧镜像。
- **配对页的插图每种语言一张**：`drawable-nodpi/illus_desktop_settings.jpg` 是英文的（系统语言不在 8 种里时用它），另外 7 种在 `drawable-<语言>-nodpi/`，目录名和字符串的一样（`b+zh+Hans`、`b+zh+Hant`、`ja`……）。
  都是桌面端演示构建（`?mock&still&open=settings&lang=<语言>`）里设置页「下载」那一段的同一块，919×504。桌面端那一页的样子变了要重拍（脚本在维护者本机 `work/1.0/p5/e2/tools/illus_shoot.py`、`illus_export.py`）；`check-strings.py` 核对 7 种语言的目录里都有这张图。
- **调试版的演示入口**（`adb shell am start … --es captaeDemo <编号>`，对照表在 `app/src/debug/.../DemoData.kt`）这一轮加了两个平时上不了屏的状态：`02-live`（任务详情里正在录的直播，两颗按钮）、`10-composer-section`（输入卡开着「只下这一段」）。
  演示数据下点「管理设备」里的电脑也弹电脑详情对话框（三颗按钮；改名、移除在演示数据下什么都不做）。

### 18.9 手机配自己部署的服务器（`captae-remote` 的客户端、`RemoteHub`、两个 App，2026-12-04）

服务器那头见 17.11。手机这头的原则是**连电脑和连服务器走同一份代码**：`RemoteHub` 的设备列表里服务器和电脑并列，任务、素材库、能力开关、边下边播、存到手机、「等它上线」的队列都不分种类，
只在三处分开。

| | 局域网里的电脑 | 自己部署的服务器 |
|---|---|---|
| 二维码 | `captae://pair?h=…&p=…&fp=…&c=…`（`PairLink`） | `captae://server?u=<https 地址>&c=…&n=…`（`ServerLink`）。扫码页两种都认：`parsePairLink` 回的 `PairLinkInfo.server` 说是哪一种 |
| 设备 id | 证书指纹 | `srv-<服务器的编号>`（配对时服务器给的，只许字母、数字、`-`、`_`：它会进缓存目录的名字）。钥匙串 / Keystore 里的键照旧是 `captae.remote.token.<设备 id>` |
| 连接 | `Client::new`：按指纹钉自签证书，不看域名；不走代理；连接 4 秒超时；地址挨个试；实时事件自己接 TLS | `Client::for_server`：只发 https（跟着跳转时也是），**系统的证书校验**，走手机上设的代理，连接 12 秒超时；实时事件用同一个 HTTP 客户端发升级请求 |
| 找它 | Bonjour / NSD、6 位数 | 只有扫码 |

- **系统的证书校验**：iOS、Android 上是 `rustls-platform-verifier`（和核心库下载时用的同一个 0.7.1，Android 上由 App 先初始化）；别的系统（电脑上跑的测试）是 reqwest 带的那份根证书。
  所以服务器的证书要是公开签发的，或者签它的根证书装在系统里。iOS 上用户装并且打开了完全信任的根证书，系统校验本来就认。
- **Android 上系统说「已吊销」时再查一遍**（下载和连服务器都有，`captae-mobile` 的 `revoked.rs`，2027-01-01）：没写 OCSP 地址的证书（Let's Encrypt、Google Trust Services 等），
  吊销列表一下不到，`rustls-platform-verifier` 就报「已吊销」。这时 `CaptaeTls.notRevoked` 只按吊销列表再查一次：列表里真有它照样拒绝，下不到就放行，主机名另外核对。
- **Android 上用户装的根证书：debug 包认，release 包不认**。这不是白来的：`rustls-platform-verifier` 在 Android 上拿 `AndroidCAStore`（系统证书加用户装的证书）直接建信任管理器，
  **不看 App 的网络安全配置**，光靠它 release 包也会认用户装的根证书（实测过：release 包拿 Caddy 的本地根证书照样连上了）。所以连服务器时多一道：
  系统的校验过了以后，`captae-remote` 的 `AlsoAsk` 再问一遍 App（`client::set_server_trust_check`，`captae-mobile` 的 `android.rs` 在初始化时接上），
  App 那头是 `CaptaeTls.appTrusts(证书链, 主机名)`，用 Android 默认的信任管理器（`TrustManagerFactory.init(null)`，照网络安全配置来的那个）判。两道都过才算过，问不成一律算不认。
  配置：release 用库自带的 `xml/network_security_config`（没有加信任的证书，按系统默认只认系统自带的）；debug 在 `app/src/debug/res/xml/` 放一份同名的把它换掉，
  `debug-overrides` 里加上用户装的。以后要让 release 也认（自己造根证书的人），在 `app/src/main/res/xml/` 放一份带 `<certificates src="user" />` 的同名文件就行，代码不用动。
  **只管连服务器**：下载（核心库的 `net.rs`）不过这一道，照旧跟着系统走，公司代理的根证书那种情况下载还是通的。iOS 上不设这一道。
- **实时事件**不自己接 TLS：`reqwest` 发一个带 `Upgrade: websocket` 的请求（单独一个只说 HTTP/1.1 的客户端），升级好的连接交给 tungstenite。证书校验和代理就和别的请求是同一套。
  只有服务器自己回的 `UNAUTHORIZED`（JSON 里带着代码）才算「被断开」；中间那层回的 401、502、503、504 只算这次没连上（反向代理的登录墙、实例正在被叫醒时不会把令牌删掉）。
- **错误的说法分两套**（代码和下一步按钮不变，`convert::for_server`）：连不上服务器不提「同一个 Wi-Fi」；被断开、过期、太旧各有服务器的说法。新代码两个：
  `cert_untrusted`（服务器的证书这台手机不认）、`not_captae`（那个地址上不是能和手机配对的 Captae，或者太旧）。
- **存什么**：`computers.json` 里服务器那一条多 `server: true` 和 `origin`，`hosts` 只有主机名。`MobileDevice`、`PairLinkInfo` 各多一个带默认值的 `server`，别的类型和方法没变。
- **对象存储**：按素材编号取文件时服务器回 302，`reqwest` 自己跟；换了主机不带 `Authorization`。续传用的 `ETag` 是最后回数据的那一头给的：
  同一个文件一会儿从服务器的临时盘给、一会儿从对象存储给时两个 `ETag` 不一样，这时续传会从头来（不会接错）。
  「存到手机」接着下靠 `If-Range` 认文件换没换，版本换了那头该回 200、给整个文件；但请求被转到限时地址以后，有的对象存储只看 `Range`、照样回 206。
  所以回了 206、`ETag` 却和记着的不一样时不接着写（会把两个版本拼成一个文件），丢掉这次的回话从头下（`Client::download_to`）。
- **存到手机的文件名**（iOS，`Model/SaveName.swift`）：照标题起，重名加序号（「标题 2.mp4」，和「文件」里重名时的加法一样）；被占的名字 = 存到手机的记录里别的素材占着的，加上磁盘上已经有的。
  同一条素材存过、那一份还在时存回原名（换新，不多一份）；同一条正在存、暂停着、上次没存成的再点一次是接着那一份。
  不加序号的话，电脑上两条同名的素材先后存，手机库里是前一条的记录、文件却是后一条的（`download_to` 遇到没有 `.etag` 的同名文件是删掉重写）。
- **界面**：「管理电脑」改名「管理设备」（桌面端设置里引用它的那句一起改）。iOS 是系统控件：两组（「已配对的电脑」「服务器」）、两行「添加电脑」「添加服务器」，设备菜单里并列；
  Android 是 `:glass` 的分组和玻璃菜单，同一个结构。服务器那一行的图标是机架（iOS `server.rack`，Android Hugeicons 的 ServerStack01）。没有新加动效。
- **新旧搭配**：绑定和协议都是加出来的。新 App 连 0.5.0 的电脑端照旧（实测见 `work/1.0/p3/e/RESULT.md`）；旧 App 不认服务器的二维码，扫了说「这不是 Captae 的配对二维码」。
- **没做的**：iPad、iPhone Duo 没有为服务器另做版式；Live Activity 没有新内容；服务器的地址换了要重新扫一次（没有在 App 里改地址的入口）。

### 18.10 发布准备：版本号、签名、隐私清单、许可、出错的说法（`apps/ios`、`apps/android`、`scripts/mobile`，2026-12-05）

1.0 第 4 阶段 D 块。渠道是用户定的：iOS 上架版（`app.captae.mobile`）先 TestFlight 再交 App Store；Android 完整版（`app.captae`）在 GitHub 发 APK 并交 F-Droid。
这一节只记做法和为什么，查到的规则原文、实测和发布那天的步骤在 `work/1.0/p4/d/RESULT.md`。

**版本号只有一个出处**：仓库根 `Cargo.toml` 的 `[workspace.package] version`。
- Android：`app/build.gradle.kts` 配置时直接读它。`versionCode = 主*10000 + 次*100 + 修订`，再乘 10 加一位 ABI（1 = arm64-v8a，2 = x86_64）：
  按 ABI 分了包，F-Droid 这类仓库要每个包的 `versionCode` 都不一样。0.5.0 是 5001 / 5002，1.0.0 是 100001 / 100002。
- iOS：Xcode 读不了 TOML，`scripts/mobile/version.sh ios` 写一份 `target/mobile/CaptaeVersion.xcconfig`（不入库，`build-rust-ios.sh` 每次顺手写），
  `project.yml` 把它当工程的配置文件；CaptaeKit 编译前核对它和 `Cargo.toml` 是不是同一个数，不一样就停下。
  构建号（`CFBundleVersion`）默认 1，同一个版本再传一次 TestFlight 时用 `CAPTAE_BUILD_NUMBER=2 scripts/mobile/version.sh ios` 或者在 `xcodebuild` 上写 `CURRENT_PROJECT_VERSION=2`。

**Android 的发布签名在仓库外面**（`app/build.gradle.kts` 开头那一段）。两种给法，环境变量优先：
`CAPTAE_ANDROID_KEYSTORE`（密钥库路径）、`CAPTAE_ANDROID_KEYSTORE_PASSWORD`、`CAPTAE_ANDROID_KEY_ALIAS`、`CAPTAE_ANDROID_KEY_PASSWORD`；
或者 `~/.config/captae/android-signing.properties`（`storeFile`、`storePassword`、`keyAlias`、`keyPassword` 四行；放在别处时用 `CAPTAE_ANDROID_SIGNING_PROPERTIES` 指过去）。
都没有时 `assembleRelease` 照旧出没签名的包、不报错（F-Droid 自己编、自己签，用的就是这种）；给了一半、密钥库文件不在时停下说清楚，不悄悄出没签名的包。
这把密钥决定以后所有更新认不认：只由维护者自己建、自己保管，不进仓库、不进 CI。

**release 开着 R8**（去代码、去资源）：arm64 的包从 34.9 MB 到 26.2 MB，省下的几乎都在 dex（29.5 → 4.9 MB，Media3 带进来的 Guava、Compose、CameraX 里用不到的）。
「按名字找」的东西 R8 从 Kotlin 代码里看不出有人在用，写在 `app/proguard-rules.pro` 里留着：UniFFI 生成的绑定和 JNA（按名字反射接口方法、结构体字段、回调）、
`CaptaeTls`（原生方法 `init`，和 Rust 按名字回调的 `appTrusts`）、`rustls-platform-verifier` 的 Kotlin 部分（它的 AAR 没有自带规则）。
裁坏了是运行时才崩，所以加了新的 JNI 入口、新的反射用法要回来补，改完装 release 包把主路走一遍（配对、播放、存到手机、连服务器）。

**不进系统备份**（`allowBackup="false"`）：App 自己的数据里有配对过的电脑和服务器的记录，令牌在 Keystore 里不会跟着备份走；开着的话这些记录会进云备份，换手机恢复出来的是一批连不上的配对。下到的文件在相册和音乐里（MediaStore），不靠这份备份。

**数据目录换了位置，记着的路径跟着改**（`crates/captae-mobile/src/relocate.rs`，`MobileCore::new` 在打开核心之前调）。iOS 的数据容器路径里有一段系统分配的编号，
从备份恢复、换机迁移、模拟器上覆盖安装以后这一段会变；素材库、队列、「存到手机」的记录里记的都是带旧编号的完整路径，文件其实跟着搬过来了，按旧路径却一个都找不到（封面全空、放不了、删不掉，0.5.0 就这样）。
每次打开把这次的数据目录和下载目录记在 `<数据目录>/roots.json`；下次打开发现不一样，就把素材库（`assets.path`、`assets.thumb`）和数据目录里那几个 json 里以旧位置开头的路径换成新位置的。
之前装的没有这份记录：从素材库里记着的路径推旧位置，换过去以后文件确实在才认。出了错只记日志，不让 App 打不开。Android 的数据目录平时不变，照样走一遍。

**iOS 上架版没配对时不摆 YouTube 那颗试用链接**（`DownloadsView.swift` 的 `shownTries`）：这时点了它只会得到一句「要交给电脑下」，而第一次打开第一眼看到的是 YouTube 的图标。配对了电脑或服务器以后照常出现。

**权限只留真的在用的**：Media3 的清单带着 `WAKE_LOCK`（设了「播放时不让设备睡」才用得上），这里到后台就暂停，用 `tools:node="remove"` 从合并出来的清单里去掉。

**连服务器时照网络安全配置的那一道（18.9）在低版本上**：`engine/src/androidTest/…/AppTrustTest.kt` 直接调 `CaptaeTls.appTrusts`，
公开签发的认、自签的不认、用户装的根证书签的不认（带对照：同一条链拿「系统 + 用户」的证书库直接校验是过的）。Android 8.0（API 26）和 11（API 30）的模拟器上跑过。
这一道不查主机名（实测 Android 的信任管理器拿主机名只去找这个域名的配置），主机名由前一道 `rustls-platform-verifier` 在 Rust 那头核对。

**iOS 的隐私清单**（`PrivacyInfo.xcprivacy`）。Apple 的规矩是：App 里每个用了「要说明理由的接口」的程序文件或动态库，装它的那个包里都要有一份清单把那一类报上。
所以按包放，依据是在程序文件里逐个查的引用（`scripts/check-privacy.py <Captae.app>` 拿编好的 App 核对「用了的都报了」，归档以后跑一遍）：

| 包 | 报了什么 | 理由代码 | 实际是什么在用 |
|---|---|---|---|
| `Captae.app` | UserDefaults | `CA92.1`、`1C8F.1` | 「存到」哪、被系统打断的任务编号、存相册的记录（自己的）；给分享扩展看的电脑名字（App Group） |
| `CaptaeKit.framework`（Rust 核心在里面） | 文件时间 | `C617.1` | `stat` / `fstat` / `lstat` / `fstatat`：Rust 标准库、tokio、zip、SQLite 读 App 自己目录里文件的大小和修改时间 |
| | 磁盘空间 | `E174.1` | `statfs` / `fstatfs`：只有 SQLite 在用（看文件系统类型来选加锁方式），不读剩余空间。Apple 给的理由没有一条说的正是这个，填了最接近的；编 SQLite 时关掉 `SQLITE_ENABLE_LOCKING_STYLE` 只去得掉 `statfs`，`fstatfs` 还在，所以这一类去不掉 |
| | UserDefaults | `CA92.1`、`1C8F.1` | `Outbox.swift` 的 App Group 那一份（取不到时退回自己的） |
| `CaptaeShare.appex` | UserDefaults | `1C8F.1` | 读 App 写的电脑名字 |
| `CaptaeLive.appex` | 没有清单 | | 正式版不用这几类接口（Debug 版里那一处是读启动参数的调试开关） |

四类都没有的：系统开机时间（Rust 标准库现在用 `clock_gettime`，不是 `mach_absolute_time`）、键盘。不跟踪、不收集数据（没有统计、没有崩溃上报、不查新版：iOS 上 `auto_update` 恒为关）。

**出口合规那一项故意不写进 `Info.plist`**。Rust 核心自己带着一套 TLS（rustls + ring）和配对用的 SPAKE2，都是标准算法，但不是 Apple 系统里的那一套；
照 Apple 的表这属于「industry standard algorithm, not provided within the Apple operating system」，在法国的 App Store 上架要交法国的加密申报，别的地区不用交文件。
`ITSAppUsesNonExemptEncryption = false` 等于声明「不用交任何文件」，只在不上法国区时才成立，所以先不写，每次上传时 App Store Connect 会问一遍、照当时的上架地区答；定下来再写回 `project.yml`。

**权限说明的英文**在 `Captae/Resources/InfoPlist.xcstrings`（键就是 `Info.plist` 的键名）；改了 `project.yml` 里的中文要一起改。

**上架版里没有 yt-dlp**（完整版见 18.11），核对的是不签名的 Release 归档：包里没有 Python、yt-dlp、QuickJS、ffmpeg 的任何文件，程序文件里没有它们的入口符号，嵌进去的框架只有 CaptaeKit。
但 CaptaeKit 里是整个共用的 Rust 核心：调用 yt-dlp 的那一层（拼参数、读输出）、yt-dlp 的更新器、几个网站自己的解析、桌面端的文字，字样都搜得到（「yt-dlp」两百多处）。
上架版在运行时走不到它们：`MobileCore` 按平台拦（认得的网站回 `unsupported_here`，别的网页只找网页里直接写着的媒体地址，`crates/captae-mobile/src/lib.rs` 的 `store_rule`、`probe_inner`，有测试），
外部程序在 iOS 上一律回 `tool`。要让程序文件里连字样都没有，得给核心库加编译开关把这几块拿掉，这一块没做。

**出错时的说法**。
- 任务失败的状态行：说明、按钮上的字、点了做什么出自一处（iOS `JobText.note` 回的 `NoteInfo.act`，Android `failInfo` 回的 `FailInfo.act`），界面和点按的处理都读它，三样不会对不上。
  15 个错误码分三种情况写：这台设备上的任务、配对着电脑 / 服务器时能交过去的、已经在电脑 / 服务器上的（手机上只能让它重试，登录、换位置都要去那一头做）。
  句子里说「电脑」还是「服务器」看这一条要用到的那一台（电脑 / 服务器上的任务是它所在的那台，这台设备上的是现在选的那台）。长按菜单里有「复制错误信息」。
- iOS 上给人看的错误文字一律用 `error.userMessage`（`CaptaeKit/ErrorText.swift`）：UniFFI 生成的 `MobileError` 自带的 `localizedDescription` 是把整个 Swift 结构打出来，不能直接放进提示。
- iOS 的提醒框（`model.notice`）根视图和每层弹出页各挂一份，只有最上面那层弹（`RootTabs.swift`；扫码页、管理设备、任务详情、输入卡）。
  只挂在根视图上的话，有弹出页开着时写提醒，系统拒绝弹出（日志里是「already presenting」），还把那一页顺带关掉（扫码页开着时实测）。
- 扫码页同一张码什么时候再认（iOS `Pairing/ScanGate.swift`，纯计算）：码一直在取景框里时系统会反复报，交出去一次以后不重复交；提醒框开着、正在配对时一概不认；
  提醒框关掉（点了取消、配对没成）以后同一张码可以再认，但要它重新进取景框、或者人点一下它，而且离关掉至少 3 秒（点的不用等）。
  所以对着一张配不上的码不会自己一秒弹一回，取消以后也不用退出去重进才能再扫。Android 的扫码页是同一个意思：同一段文字相机只交一次，换一张码或者重新进扫码页才再交，「从图片识别」是人点的、每次都交。
- iOS 的文字表：句子里要填名字的写成整句词条（`named { … }`、`ThisDevice.line { … }`），不拼半句；拿枚举原始值当键的（素材库的类型和排序、输入卡的格式、设置里的选项）编译器提取不到，
  在文字表里标成 `manual`。`apps/ios/scripts/check-strings.py` 核对每条要翻的 8 种语言都有、占位符对得上（见下面「iOS 的语言」）。

**许可证全文随包发**，「设置 › 关于 › 开源许可」里点一项看全文，出处只有仓库的 `licenses/` 和 `LICENSE` 一份：
Android 构建时把包里实际带着的那几样收进 `assets/licenses/`（`app/build.gradle.kts` 的 `collectLicenses`：引擎的 Python、yt-dlp、QuickJS、FFmpeg 和各自的 `SOURCE.md`，
Rust 依赖的清单，Maven 依赖的清单，Apache-2.0 全文，Captae 的 AGPL-3.0）；FFmpeg 是 LGPL，对应源码和编译方法就是那份 `SOURCE.md`，点开第一屏就是。
iOS 把 `LICENSE` 和 `licenses/rust-crates-mobile.md` 当资源打进去（iOS 不带引擎，也不用第三方 Swift 包）。

**辅助功能**。iOS 的玻璃、减少透明度、增强对比度交给系统；辅助功能的大字号下几处并排的改成上下排（素材库放不下两列时一列、筛选的两颗、扫码页的两颗按钮、关于页的许可证名字）。
iPhone Duo 展开横放时关于页和许可全文页用设置页同一个容器（`CreaseColumns`），字不压在折痕上。
iOS 上「放不下怎么办」的几种写法（1.0 第 5 阶段 E1，8 种语言在最大的辅助功能字号下逐页看过）：
- **先量再排，不先截**：并排的一行用 `ViewThatFits` 从宽到窄列几种排法，放得下哪种用哪种。`Design/Surfaces.swift` 的 `FitRow` 是最常用的一种（并排放不下就上下排）；
  状态行（`StatusRow`）的按钮并排时照自己的宽度、上下排时可以折行，各处不要再给它的按钮写 `.fixedSize()`（写了的话长的译文会把整张卡片撑出屏幕）。
- **「现在选的是什么」不截**（输入卡的格式、素材库的分类和排序、设置里各项的值）：放不下就换行或者换到下一行。设置里系统的 `Picker` 在辅助功能的大字号下换成点进去选的样式（`wrappingValue()`），
  菜单样式会把值截成「Fotos…teien」。**名字可以截**（电脑的名字、片名、主机名是用户起的，多长都有可能）：输入卡的去向在平常的字号下放不下时截名字，卡片不因此变高。
- **胶囊折了行就不是胶囊**：会折行的胶囊（`SecondaryButtonStyle`、输入卡的 `Chip`、剪辑页的导出条）底用圆角矩形，半径取到一行时看起来还是胶囊。
- **有上限的地方写明上限**：剪辑页的片段胶囊和导出条只跟到 `accessibility1`（`.dynamicTypeSize(...accessibility1)`）：它们旁边是按点数画的时间轴，字再大这一屏就只剩它们了。
- 只写 `frame(maxWidth: .infinity)` 的话，里面的东西比外面给的宽时这一层照里面的宽；要钉在外面给的宽度得写 `frame(minWidth: 0, maxWidth: .infinity)`（剪辑页时间轴放大以后崩过，就是量到了被撑大的宽度）。
Android 的面板和对话框的表面只吃掉点按（`swallowTaps`），不用空的 `clickable`：那样读屏会把面板里所有不可点的文字并成一个落点。Android 没有系统级的「减少透明度」，玻璃只按系统版本分档。

**F-Droid 的元数据**在 `apps/android/app/fastlane/metadata/android/<语言>/`（`en-US`、`zh-CN`）。位置是照 fdroidserver 的规矩来的：
构建配方里 `subdir` 写 `apps/android/app`，它就在 `<subdir>/fastlane/metadata/android/` 下找；放在别处（比如 `apps/android/fastlane/`）不认。
更新说明的文件名是 `versionCode`，两个 ABI 的包各一个。图标由 `apps/android/scripts/render-store-icon.swift` 照自适应图标的三层画成一张 512 的方图。

**iOS 的语言**（1.0 第 5 阶段 B1，2026-12-05）。和桌面端一样 8 种（`docs/I18N.md` 第 1 节），跟着系统走，App 里没有语言开关；系统「设置 › Captae › 语言」里可以单独给它选。
- **用哪一种是系统定的**：系统按用户的首选语言顺序，在包里找第一个有 `.lproj` 目录的语言（带地区的先退到不带地区的：`es-MX` → `es`，`zh-HK`、`zh-MO` → `zh-Hant`）；
  一个都没有时用包的开发语言（`CFBundleDevelopmentRegion`）。出处：Apple Technical Q&A QA1828「How iOS Determines the Language For Your App」、
  `CFBundleDevelopmentRegion` 的文档（「The system uses this key as the language if it can’t locate a resource for the user’s preferred language」）。
- **所以开发语言写英文**（`project.yml` 的 `developmentLanguage: en`，三个包的 `Info.plist` 都读 `$(DEVELOPMENT_LANGUAGE)`）：系统语言不在这 8 种里的用户看到英文。
  以前写的是 `zh-Hans`，意大利语的用户看到的是中文。
- **源码里的原文照旧是简体中文**，和开发语言是两回事：两份文字表（`Localizable.xcstrings`、`InfoPlist.xcstrings`）的 `sourceLanguage` 是 `zh-Hans`，
  代码里 `String(localized: "…")`、`Text("…")` 的键就是中文。编出来 `en.lproj` 里是全部英文，`zh-Hans.lproj` 里只有键不是原文的那几条（`download.verb` 这类）；
  简体中文的用户查不到的键显示键本身，就是原文。iOS 26.5、27.0、27.1 的模拟器上都看过：系统是简体中文时照旧是中文，没有被英文那一份抢走。
- **某种语言缺一条时显示的是键（中文），不会退回英文**：系统选定一种语言以后只查那一种。所以 8 种语言必须条条都有，靠 `scripts/check-strings.py` 把关
  （缺的、空的、状态不是 `translated` 的、占位符对不上的、过期的；英德西法里混着中文、韩文里混着汉字假名、繁体里漏转的简体字；多出来的第 9 种语言）。
  Release 配置编 App 时会先跑它（`project.yml` 里 Captae 目标的「检查文字表」），有问题就停下；Debug 不拦，开发时可以先只写中文和英文。
- **按数量变的句子**（英、德、西、法）用文字表的 plural variations，第一个参数是数量；有两个以上占位符的译文都写序号（`%1$lld`、`%2$@`）。
  法文 0 和 1 都算 one 是系统的规则，和桌面端一致。中、日、韩只有一种写法。
  **英文按数量分了的条目，简体中文要自己写一条**（值就是键，`state` 是 `translated`）：按数量分的那种是另一种资源（stringsdict），简体中文里查不到时系统退到开发语言，
  不像普通条目那样显示键本身，简体中文的界面上就成了「3 segments · 4:52 total」（1.0 第 5 阶段 E1 实测）。`check-strings.py` 有一条专查这个。
- **网站的名字按界面语言显示**（`Model/Site.swift` 的 `Site.Known`）：哔哩哔哩、抖音在中文里是中文名（繁體「嗶哩嗶哩」），别的语言里是 Bilibili、Douyin；其余几家各语言同一个写法。
  判断「是哪一家」只看任务的 `plat` 和链接，不拿显示出来的名字去比（名字跟着语言变）；素材上只有名字没有 `plat` 时用 `Site.known(named:)`，它认各语言的叫法。
- **配对页的示意图每种语言一张**（`Resources/Pairing.xcassets/pair-settings.imageset`，图里是桌面端设置页的那一小块，上面有字）：资源目录里按语言放 8 张，不带语言的那一张是英文，系统语言不在 8 种里时用它。
  单独放一个资源目录、只让主程序带着：两个扩展用不到，不必各带 8 张。重新出图的脚本和原图在维护者本机 `work/1.0/p5/e1/`（`tools/illus_shoot.py`、`illus/`）。
- **填进句子里的名字**（`named { … }`、`ThisDevice.line { … }`，`Model/Site.swift`）：名字是字母开头结尾、又紧挨着汉字或假名时两边各补一个空格；紧挨着韩文时不补，助词要贴着前面的词（「iPhone에서」）。
  韩文的译文不在占位符后面接随前一个字变的助词（`docs/I18N.md` 第 7 节）。
- **交给 Rust 核心的语言**用界面实际用的那一种（`Bundle.main.preferredLocalizations`，`LocalEngine.systemLanguage`、分享扩展的 `openCore`），核心给的出错说法、任务记录和界面是同一种。
- 术语照 `docs/I18N.md` 第 8 节和桌面端各语言的词表；「照片」「文件」「灵动岛」「实时活动」这些系统的名字照 Apple 在那种语言里的叫法。新加一句的流程写在 `scripts/sync-strings.sh` 开头。

**Android 的 8 种语言，系统语言不支持时显示英文**（1.0 第 5 阶段 B2）。和桌面端同一条规矩（`docs/I18N.md` 第 1 节）。
- **默认资源是英文**（`res/values/strings.xml`），简体中文原文在 `values-b+zh+Hans/`，繁體中文在 `values-b+zh+Hant/`，另外五种在 `values-ja/`、`-ko/`、`-de/`、`-es/`、`-fr/`（`app`、`glass` 两个模块各一套；`engine` 没有给人看的字）。
  Android 找资源的顺序是：用户语言列表里的每一种，先找一样的、再找父语言、再找同一父语言下的别的地区；都没有才用默认资源。所以「不支持时显示什么」只能由默认资源定，原来默认是中文，意大利语的手机看到的就是中文。
  中文按文字分目录（`b+zh+Hans` / `b+zh+Hant`）、不用 `values-zh/`：Android 不跨文字回退，光写 `zh` 会被当成简体，台湾、香港、澳门的手机落不到它；按文字分以后 `zh-Hant-HK`、`zh-Hans-SG` 这些都落得到。
  出处：<https://developer.android.com/guide/topics/resources/multilingual-support>（「Improvements to resource-resolution strategy」「Multi-script languages」两节）。
- **每种语言一条都不缺**，不靠回退：缺一条时 Android 退回默认资源（英文），繁体缺了也是退到英文、退不到简体（不跨文字）。
  `python3 apps/android/scripts/check-strings.py` 核对 8 种语言的键一样多、占位符的序号和类型对得上、没有会出错的写法；加一条、改一条以后跑它。各语言写法都一样的（名字、纯格式）在默认资源里标 `translatable="false"`，别的语言不放。
- **包里只留这 8 种**：`app/build.gradle.kts` 的 `androidResources.localeFilters`。不筛的话依赖库（Compose、Media3、CameraX）带的几十种语言都在包里，系统是意大利语时界面是英文、读屏念的「已选中」「关闭」却是意大利语。
  中文除了 `b+zh+Hans`、`b+zh+Hant` 还要列 `zh-rCN`、`zh-rTW`、`zh-rHK`：依赖库的中文是按地区放的，不列会被筛掉。
- **核心库用哪种语言跟着资源走**：每种语言的 `strings.xml` 里有一条 `core_lang`，写着核心库认的代码（`en`、`zh-CN`、`zh-TW`、`ja`……），`CaptaeRuntime.systemLanguage()` 读它传给 `MobileCore`。
  原来是拿系统的第一种语言另判一遍，语言列表是「意大利语、中文」时界面取到的是中文资源、核心给的说法却是英文；读同一份资源就不会对不上。
- **名字占位符的自动空格**（`Str.kt` 的 `cjkFormat`）汉字、假名都算，和核心库 `i18n.rs` 的 `is_cjk` 一条；日文、中文的模板里 `%1$s` 两边不手写空格。
- **带数量的句子用 `plurals`**（1.0 第 5 阶段 E2）：界面里 `plural(R.plurals.x, 数量)`、不在界面里的 `Str.plural()`（`Str.kt`；模板里还有别的占位时把全部的值按序号写出来）。
  英、德分 one / other；西、法另写 many（一百万这类整数走它，写成和 other 一样）；中、日、韩只有 other。每一种写法里都带着数字的占位（法文 0 和 1 都算 one）。
  德、西、法的写法照 iOS 文字表的复数变体（「1 Objekt」「3 Objekte」）。`check-strings.py` 核对每种语言该有哪几种数量、占位符对不对得上。
- **和 iOS 同一个东西同一个名字**：原文和 iOS 文字表相同的条目，6 种语言照 iOS 的译法。有意不一样的只有两类：系统自己的叫法照 Google 的（粘贴、复制、相册：貼り付け、Einfügen、複製、フォト），「下载」当页面名时照桌面端术语表。
  德文的「下载」一律是 herunterladen 的各种形式，不单用 laden（手机上容易读成「充电」），两个 App 一样。
- **别处给的站点名换成这边的叫法**（`JobView.kt` 的 `localSiteName`）：素材的来源、出错说明里的站点名是核心给的字，电脑上的素材和任务是那台电脑（或服务器）按它自己的语言给的。
  认得出是哔哩哔哩、抖音（各语言叫法不一样的只有这两家）就换成这边界面语言里的叫法（Bilibili / 嗶哩嗶哩 / Douyin），别的原样；和 iOS 的 `Site.known(named:)` 同一个做法。任务卡上的站点名本来就按 `plat` 取这边的叫法。
- F-Droid 的元数据（上一条）还是只有 `en-US`、`zh-CN` 两套。

### 18.11 iOS 完整版：手机自己下 YouTube、B 站这些网站（`apps/ios/Engine`、`apps/ios/Captae/Full`、`scripts/mobile/ios-engine`，2026-12-31）

用户定的（2026-12-31，推翻 12-03 的「iOS 完整版不做」）：做 TestFlight 内部测试版，再在 GitHub 放一个 IPA 让用户自己签名安装。**不交 App Store**：
审核指南 5.2.3 不许没授权就下第三方网站的媒体。上架版（`project.yml`）一行没变，完整版是在它上面加的 `project-full.yml`，多出来的 Swift 代码都在 `#if CAPTAE_FULL` 里，上架版的包里没有。

**引擎**。iOS 不让 App 起子进程，所以每个「程序」是一次函数调用（`captae_engine.h`）：给参数和三个文件描述符，返回退出码。
- yt-dlp 在内嵌的 Python（BeeWare 的 Python-Apple-support）里运行，它自己要起的 ffmpeg、ffprobe、qjs 由 `captae_host.py` 换成同一套函数调用。
- ffmpeg、ffprobe 是官方源码里的 fftools，编译时带上 `captae_fftools.h`，全局变量集中到一个段，运行前后存取，能在一个进程里反复运行。同一时间只有一个 ffmpeg，后来的排队；ffprobe 是另一份，不用等 ffmpeg。
- QuickJS 直接链进来，给 yt-dlp 解 YouTube 的验证。
- 核心库这边 `EmbeddedRunner` 说有哪些工具，`tools/inproc.rs` 把一次函数调用包成和子进程一样的 `Proc`（标准输出、停止、收尾都一样），上面的下载代码不分平台。编号从 `0x7000_0000` 起，不会和真的进程号混。
- iOS 上不更新 yt-dlp（2.5.2 不许下载代码），换版本就是发新的一版 App。

**App 里的网页**（`crates/captae-mobile/src/web.rs`，Swift 是 `Full/SiteWeb.swift`）。登录网站、人机验证用一张 WKWebView 的 sheet；读抖音用一块看不见的 WKWebView（放在窗口最底下，不放进窗口的话系统会让脚本停下来）。
两样用同一份网页存储、同一个 User-Agent（`login_user_agent`）。有登录规则的网站登录好了自己关上（登录 cookie 的指纹变了就算），别的网站和验证要点「完成」。
B 站的登录页例外，报手机的 User-Agent（`LoginWeb.phonePages`）：电脑版登录页有 1100 点宽，手机上先看到的是一张要用手机扫的二维码。User-Agent 里 Safari 的版本照系统版本写。

**挑哪种编码**。手机解不了 AV1（iPhone 15 Pro 以前的）时先要 H.264，再比清晰度：YouTube 的 1440p、4K 只有 AV1，下回来存不进相册也放不了。

**图集**（小红书图文、抖音图集）整组存进相册。Android 一样（18.12）。

**分享扩展**里不带引擎（扩展的内存上限小），点了「下载」以后打开 Captae 才读信息、开始下。

编法：`scripts/mobile/ios-engine/` 里依次 `fetch.sh`、`build-libs.sh`、`build-engine.sh`、`stage.sh`（要 Python 3.14，用 `CAPTAE_HOST_PYTHON` 指），再 `scripts/mobile/build-rust-ios.sh`，
然后 `cd apps/ios && xcodegen generate --spec project-full.yml`。引擎在 Linux 上也能编（`build-libs.sh host`），`crates/captae-core/tests/embedded_live.rs` 用它真下一遍，改引擎时先在这里测。
出包用 `scripts/mobile/build-ipa.sh`：不带参数出给用户自己签名的 IPA（不用开发者账号；带一份写着 App Groups 的临时签名，签名工具照着去申请），
带 `testflight` 出能传 TestFlight 的包，标成只能内部测试（`testFlightInternalTestingOnly`），传上去以后加不进外部测试、也交不了审核。两种都只出包，不上传。
AltStore 一类的工具会把 App Group 改名，改成的名字写在 `Info.plist` 的 `ALTAppGroups`，`SharedStore.groupID` 优先用它，不然分享扩展存的任务 App 看不到。

同步界面文字（`sync-strings.sh`）要用完整版的编译结果：用上架版的话，只在完整版里的那些会被标成过期。

### 18.12 Android 完整版补齐网站这一块（`apps/android`，2027-01-01）

Android 从 1.0 起就是完整版（引擎在包里，用子进程运行，18.8、18.10），缺的是要用网页的那几样：登录、人机验证、读抖音。这次接上，和 iOS 完整版（18.11）用同一份 `crates/captae-mobile/src/web.rs`。

- **网页那一头**是 `core/SiteWeb.kt`（系统 WebView 加 `androidx.webkit`）。读抖音的那块看不见的网页不挂到界面上，WebView 不挂也照样运行脚本（iOS 的 WKWebView 不行）。
  不下图片。第 1、3 次打开时不加载抖音的签名脚本 `bdms`（`PageTask.block` → `shouldInterceptRequest` 回一份空脚本，和无界面浏览器那一路同一个办法）：照常加载时网页的详情请求有时一直被拦，
  App 刚装好、手机刚开机时更容易碰上。第 2 次照常加载，防着哪天抖音非要签名。每次最多等 45 秒（别处 20 秒）。
  进页面就要运行的脚本用 `addDocumentStartJavaScript`，只在主框架里生效；每次跳转先问核心要不要拿走这个地址（`task.take`），拿走的不再加载。
- **User-Agent** 报 Linux 版 Chrome（`chrome_linux_ua_for`），主版本号取手机上 WebView 的，启动时用 `set_web_chrome` 告诉核心，下载时的请求头跟着一致。B 站登录页例外，报手机 Chrome，道理和 iOS 一样。
- **cookie** 用 `CookieManagerCompat.getCookieInfo` 一个域名一个域名地取（Android 没有「列出全部 cookie」的接口），查哪些域名由核心的 `web_domains()` 给。
  WebView 太旧、没有这个接口的，退回只有「名字=值」的老接口，当成整个网站都能用的。手机上根本没有 WebView 时才不接：登录的入口不出现，抖音读不了，别的照常。
- **代理**：设置里填了代理，网页也走它（`ProxyController`）。
- **界面**：登录是一整页（`ui/login/LoginScreen.kt`），标题下面写着当前网址，有登录规则的网站登录好了自己关上，验证和别的网站点「完成」。设置里加「已登录的网站」，能退出。手机上自己下载失败的任务，按钮直接打开登录或验证；配对的电脑上的任务还是老样子。
- **图集**整组存进相册（`MediaSaver.saveGallery`），小红书在 Android 上因此放行。

实测用 debug 包：`scripts/mobile/android-smoke.sh` 靠启动参数 `captaeAdd` 加任务、读日志等结果、截图、列出相册里存了什么；release 包不认这个参数。
GitHub 上手动触发的「安卓完整版」流水线（`.github/workflows/android-full.yml`）在 x86_64 模拟器里跑它。编法照旧（`scripts/mobile/android-engine/`、`build-rust-android.sh`），这次起在 Linux 上也能编。

