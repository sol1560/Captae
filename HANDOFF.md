# Captae 交接文档

2026-11-24 第三轮交接（含收尾修补和最后一轮，版本 0.2.0），2026-11-26 补了公开发布前的改动。2026-11-28 发了 0.3.0、2026-11-30 发了 0.4.0、2026-12-03 发了 0.5.0（见下面「公开发布」「0.4.0 发版前的测试和修复」「0.5.0 发版前的测试和修复」）。
2026-12-05 补了 1.0 这一轮：七块的开发都合在本地分支 `rc/1.0` 上，**还没发版、没推送**，见「1.0（2026-12-03 — 12-05…）」那一节。
2026-12-08 补了「加入 Apple Music」和 1.0 候选版发版前的审查：都在本地分支 `apple-music` 上（从 `rc/1.0` 开出、比它多 44 个提交），**同样没发版、没推送、版本号没改**，见「加入 Apple Music，和 1.0 候选版发版前的审查」那一节。
2026-12-17 起修 issue、推迟手机版、修安全扫描的 23 条、准备发 1.0：都在 `release-1.0`（从 `apple-music` 开出，1.0 从这个分支发），12-26 发布了 v1.0.0，12-27 加了入群邀请、修了两个问题以后**原地覆盖了一次**（版本号还是 1.0.0），见「修 issue、推迟手机版、准备发 1.0」那一节，以它为准。
2026-12-29 把 PR #34 到 #40 合到一起测过，同一天发布了 v1.1.0，见「1.1.0 发版前的合并、测试和修复」和「公开发布」两节。
2026-12-31 把 PR #43 到 #65 合到一起，准备发 1.2.0，见「1.2.0 发版前的合并、测试和修复」那一节。
下面是真实状态：做了什么、怎么构建和测试、测到什么程度、还有什么没做。
设计和架构看 `docs/DESIGN.md`，界面规范看 `docs/design/README.md`，动效看 `docs/MOTION.md`，多语言看 `docs/I18N.md`，自己部署看 `docs/DEPLOY.md`，许可证看 `docs/LICENSING.md` 和 `THIRD_PARTY_NOTICES.md`。

## 现在是什么

macOS、Windows、Linux 上的开源下载器（AGPL-3.0-or-later），四块共用一个 Rust 核心库：

- 桌面端（Tauri 2 + React 新界面）：下载、素材库、AI 助手、浏览器插件四页，设置，上手引导，登录窗口。
- 浏览器插件（Chrome 系，MV3）：网页上的下载按钮和清晰度菜单、进度卡片、右键菜单、工具栏面板，可以带上浏览器里的登录状态。
- 命令行 `captae`：浏览器插件的 Native Messaging 宿主、AI 助手用的 MCP 服务器，以及 probe / download / update / engine / status 等命令。
- `skills/captae/SKILL.md`：写给 AI 助手的工具说明。

1.0（在 `rc/1.0` 上，还没发）另外加了两块，也用同一个核心库：

- 自己部署的网页版 `captae-server`：同一套界面在浏览器里用，Docker、Railway、Cloudflare 三种部署办法。
- 手机 App：iOS（iPhone、iPhone Duo、iPad，SwiftUI）和 Android（Compose），能自己下载，也能配对电脑或自己的服务器。

## 第三轮（2026-11-23 — 11-24）做了什么

- **下载可靠性**：失败都归到 15 个错误码，界面、插件、AI 助手都按错误码给原因和下一步按钮，不再只有一句「读取视频信息失败」；安装包附带 deno（从访达打开时 yt-dlp 找不到 JS 运行时，YouTube 读不了，这是第二轮最主要的失败原因）；
  yt-dlp 换成官方目录版并每天自动更新（官方公钥验签、核对 SHA256、自检通过才切换、坏了自动退回）；跟随系统代理或手动代理；播放列表和多视频帖子让用户选；限流时自动重试；
  读不到公开 YouTube 视频时换一组客户端再试；附带的 ffmpeg 读 https 用系统根证书包；aria2 暂停后能续传；入库前核对（网页、单张图片不再当成视频入库）；付费内容只拿到试看片段算失败；
  认出直播和电台流，「从现在开始录」和「停止并保存」；结束整棵进程树（不再留下孤儿 ffmpeg）；转换、字幕、剪辑、拼接、预设、发给 AI 都能取消，半成品和中间文件会删掉；几种链接先改写成能下的地址。
- **登录和人机验证**：Captae 里的登录窗口（两块 webview、命令白名单、拦截规则、单独的登录存储，做法见 DESIGN 第 5 节）；下载时带 cookies（临时文件，用完就删，YouTube 只在需要时才带）；
  设置里「已登录的网站」和默认关的「也读取浏览器里的登录状态」；插件带浏览器的登录状态（下载、读取信息、发给 AI）。
- **几百个网站实测**：682 条链接、251 个网站，用发布版命令行在模拟安装包、模拟从访达打开的条件下跑，按结果修了 19 类问题（见下面「测试状态」）。
- **新界面**：桌面端从原生 HTML 改成 React 19 + Vite + affectUI 免费组件（原样放在 `apps/desktop/src/components/ui/`）+ Motion + Sonner + Hugeicons Free，第二版设计「轻玻璃」（中性近白、唯一强调色、只给浮在内容上的东西用玻璃，规范在 `docs/design/README.md`）。
  第二轮的原生 HTML 界面（`apps/desktop/ui/`）已删，git 历史里有。演示后端（`?mock`）能在普通浏览器里看全部界面，截图在 `screenshots/`。
- **插件改版**：网页部件和工具栏面板按第二版重做；面板改成 React（源码 `apps/desktop/src/extension-popup/`，构建产物在 `extension/popup/`）；带登录状态的开关按网站记；
  宿主看父进程认出是 16 家浏览器里的哪一家；计划里的 11 项逐项实测通过，B 站开着登录状态真的下完。
- **动效**：全应用按课程和录屏实测评审过一遍，规矩和数值写进 `docs/MOTION.md`，系统「减少动态效果」时每一处都只淡入淡出。
- **其他**：插件或命令行要求打开某条素材 / 某个任务时直接跳过去；AI 调用记录里要登录的失败有「登录 X」；「发给 AI」测试用的不写剪贴板开关；文档、第三方声明、开源检查、打包检查脚本。
- **录直播收尾**：桌面端、插件网页卡片、工具栏面板三处都能「停止并保存」（卡片和面板里「取消录制」先问一句）；最多录多久（AI 助手 `max_minutes` 默认 10 分钟、最多 180，命令行 `--max-minutes`，桌面端不加设置）；
  命令行录制中第一次 Ctrl-C 停止并保存、第二次直接退出，没整理的原始数据保留 7 天、之后启动时自动删（`recordings.rs`，桌面端等着整理的不删）；
  **录过的直播不算「下载过了」**（素材库新加 `live` 列，查重跳过它，插件按钮、菜单、面板都一样，普通视频照旧）。
- **剪贴板提示改成「复制了、1 分钟内打开 Captae 才问」**（11-24 用户提的）：复制那一刻桌面端和插件都不弹；Captae 只看剪贴板的变更次数、拿到焦点时才读一次；
  Captae 没开时插件经宿主记下复制的链接和时间，打开时用；插件网页上的复制卡片和面板里「复制视频链接时问我」开关删了。侧栏「浏览器里发现的」只放最近 3 条视频和声音。做法见 DESIGN 9.1。
  侧栏底部「AI 助手」那一行：原来写连着的 AI 助手的名字，名字很长（`local-agent-mode-captae 等 2 个`）时把「AI 助手」挤没、压到设置按钮上；
  改成只写状态（已连接 / 已连接 N 个 / 未连接 / 已关闭），名字在鼠标停上去的提示里，AI 助手页和上手引导第 4 页照旧写全名。
- **更稳**：失败信息带网站名字（`site`，「登录芒果TV」）；asset 协议从 `$HOME/**` 收窄成按需放行；插件和 Captae 之间一时没回话时多等一会儿，卡片不再误报「Captae 关掉了」、面板「全部下载」不再悄悄漏一条；
  桌面端收到 SIGTERM、SIGHUP、SIGINT 时和 ⌘Q 一样收拾（不再留下孤儿 yt-dlp、ffmpeg、aria2c，不再留下 `control.json`）；暂停着的任务重开几次都还是暂停（以前第二次重开会自己开始下）；
  插件卡片「从现在开始录」不再在 Captae 的下载列表里留一条「这是正在进行的直播」失败任务。
- **打包**：版本 0.2.0；用 Developer ID 证书签名、经过 Apple 公证（app 和 dmg 上都钉着公证结果）；附带的 aria2c 改成在没装 Homebrew 的 Mac 上也能用（见下面「打包」）；
  前端 `@tauri-apps/api` 和 Rust 的 tauri 对齐到 2.11；用 9 月的旧版造数据核对过升级（见「测试状态」）。

前两轮（2026-09-26 交接）做了第一版功能和逐个控件的补齐：三个下载引擎、队列、SQLite 素材库、转换、剪辑、拼接、字幕、预设、「发给 AI」、本地控制接口、MCP 服务器、插件、Skill，打出了第一个 dmg。

## 多语言（2026-11-24 晚，第三轮之后）

- 界面、提示、命令行输出支持 8 种语言：简体中文（原文）、English、繁體中文、日本語、한국어、Deutsch、Español、Français。设置最上面「通用 › 语言」，默认跟随系统（系统语言都不支持时用英文），换了马上生效，不用重开。
  桌面端、命令行、MCP、插件宿主读同一项设置；浏览器插件跟 Captae 实际用的语言，电脑上没有 Captae 时跟浏览器。写法、词表、术语、检查脚本见 `docs/I18N.md`，架构见 DESIGN 第 13 节。
- 只能写一种语言的地方用英文（用户定的）：安装包窗口（标题「Drag Captae to Applications」，快捷方式叫 Applications）、给 AI 看的说明（MCP 的工具说明、错误里的 `next`、`skills/captae/SKILL.md`）、打包配置的 `shortDescription`、各 crate 的 `description`。
  macOS 菜单栏换成自己建的、跟着语言换的菜单（`src-tauri/src/menu.rs`）。
- 词表一共约 2180 句原文（界面 1247、核心库和命令行 701、插件网页部件 232），7 种语言都齐（`python3 scripts/i18n.py check --strict` 通过）。
  英文和其他 6 种语言都是 AI 按 `docs/I18N.md` 的术语表和风格翻译、几种语言之间互相对齐过的，还没请母语的人看过。
- 界面和插件不再拿文字做判断（文字跟着语言变），后端加了几个固定字段：`fail.reason`（`image_post` / `radio`）、`fail.brief`、`job.untitled`、`job.probeAt`，固定代码的错误（`NOT_RECORDING`）。
  `ErrorCode::next_step` 只有英文（给 AI 看），命令行给人看的下一步用 `cli_hint`。
- 另外修了：网页里右键「用 Captae 下载」报错、卡片出不来（`shortUrl` 没有定义，第三轮删复制卡片时连定义一起删了）；字幕翻译的目标改成界面语言（原来写死「中文」，判断「已经是这种语言」也跟着改）。
- 以后加给人看的文字：代码里写中文原文，包上 `t()` / `tr!` / `tr()`，英文词表里加一条（`check` 会查）；其他 6 种语言可以攒一批再翻（`i18n.py export <语言>` 导出、翻好 `import`，再 `tidy`、`quotes`）。没翻的显示英文（繁体中文显示简体原文）。

## Windows / Linux 版（2026-11-24 — 11-25）

- 新增 Windows 10/11 x64（NSIS 安装程序，装给当前用户、不签名）和 Linux x86_64（deb、AppImage，Ubuntu 22.04 上打）版，功能和 macOS 一样，含登录窗口和浏览器插件。
  和 macOS 不一样的地方、为什么这样做，写在 `docs/DESIGN.md` 第 14 节；安装说明在 README；检查规矩在 AGENTS.md。
- 打包：`scripts/build-release-windows.ps1`（在 Windows 上）、`scripts/build-release-linux.sh`（在 Ubuntu 22.04 上），各自最后跑 `check-bundle-windows.ps1` / `check-bundle-linux.sh`。
  本机只能交叉检查 Windows 编译（`cargo check --target x86_64-pc-windows-gnu`）、在 Docker 的 Ubuntu 22.04 里跑 Linux 测试。
- 实测：在 Devin 的 Windows Server 2022、Ubuntu 22.04 虚拟机上打包、安装、逐项实测了 6 轮，按结果修了二十多处（yt-dlp 在 Windows 上丢全角字符、WebKitGTK 放不了 asset 协议的视频、
  Chrome 给插件宿主的 `DBUS_SESSION_BUS_ADDRESS=disabled:`、登录后读到正在关的 webview、识别脚本写死 `/dev/null`、PyAV 19 不兼容……）。最后一轮全部通过：
  下载（直链、下载引擎、全角文件名）、暂停 / 取消 / 退出不留孤儿进程、录直播停止并保存、素材库播放 / 转换 / 剪辑 / 字幕、语音识别安装和转文字、剪贴板提示、
  Chrome / Edge 插件（宿主登记、网页按钮、工具栏面板、插件拉起 Captae）、登录窗口 10 项（含 Google 登录页不被拦）、系统代理、yt-dlp 自动更新、MCP、安装和卸载。
  截图、录屏和每轮记录在维护者本机 `work/winlinux/runs/func/`。
- 已知做不到 / 没测的：Windows 11 悬停最大化按钮出贴靠布局（Win+Z 能用）；标题条右键没有系统菜单；Linux 固定三个窗口按钮在右边；
  Windows 上 Chrome / Edge 的登录状态读不了（app-bound 加密，设置里写明，可选 Firefox）；Flatpak / Snap 版浏览器的插件要用户放宽沙盒；
  YouTube、B 站在 Devin 的机器上被人机验证和地区限制拦，没在 Windows / Linux 上真的下过；ARM 版没有安装包。
- 主目录新加的 `crates/captae-core/src/engine/remux.rs` 有三个测试把结果和本机 ffmpeg 精确比对（起点差 0.2 毫秒也算不过）：
  Mac 上的 ffmpeg 8.0 能过，Linux 容器里的 ffmpeg 4.4、9.0 和 GitHub 的 macOS 机器上各有不过的；2026-11-26 `ts_h264_aac` 改成起点允许差 2 毫秒（CI 上差 0.22 毫秒），另外两个照旧，在别的 ffmpeg 版本上不过时照这样改。

## 存网页、复刻整站、用 AI 复刻（2026-11-28，分支 `page-capture`）

起因：用户看了 open-design（nexu-io/open-design）的网页剪藏插件和 web-clone 技能，要 Captae 的插件也能把网页存下来、把整个网站复刻下来，
复刻不好的时候经本机的 magpie 调模型重写。三块都参考了它们的思路，代码没有复制。计划和过程记录在维护者本机 `work/page-capture/`（`PLAN.md`、测试脚本、`out/` 里的截图和结果）。

- **存网页**：右键「把这个网页存下来」、工具栏面板「这个网页」卡片右边「存下 › 存成网页」。整个网页定格成一个 .html（样式、图片、字体、视频和 canvas 当时的画面都在文件里，
  网页自己的脚本全部去掉），断网用哪个浏览器都能打开。Captae 开着就放进素材库（新的素材种类 `page`，文件在「文稿 › Captae」），没开就存到浏览器的下载文件夹。
  代码 `extension/lib/snapshot.js`、`content.js` 的 `savePage`、`crates/captae-core/src/web.rs`。
- **复刻整站**：右键「复刻整站…」、面板「存下 › 复刻整站…」（要 Captae 开着）。开一个录制窗口，用 Chrome 的调试接口把打开网页时的每个请求原样录下来（可以连同链接到的同站网页，最多 30 页），
  放进素材库（新的素材种类 `site`，一个文件夹）；打开时 Captae 在本机起回放服务，Service Worker 按录下的回答，原网站的脚本照样运行、断网也行。
  代码 `extension/lib/clone.js`、`crates/captae-core/src/site.rs`。插件 manifest 加了 `debugger` 权限，录的时候浏览器顶上有「正在调试」的横条。
- **用 AI 复刻成可改的工程**：插件页 `popup/ai.html`（源码 `apps/desktop/src/extension-popup/ai/`），只在找得到本机 magpie 时出现。选复刻过的网站、哪一页、magpie 里的模型，
  模型照录下的整页截图和网页大纲（`extension/lib/outline.js`）写 `index.html` + `styles.css`，写进复刻文件夹的 `project/`，截图和原网页对照，差得多就再改，最多 3 轮。
  用的是 magpie 里配的模型额度。素材库里有工程的整站可以预览、在访达中显示。
- 素材库顶栏多一个「网页」分段（`page` 和 `site` 一起，查询时 `kind: web`）；AI 助手的 `library_query` 也认 `page`、`site`、`web`。做法见 DESIGN 第 8 节「存网页」「复刻整站」「用 AI 复刻」。
- 测试：
  - 存网页：本机测试网页 20 多种情况全对；apple.com、anthropic.com、openai.com、aside.com、hark.com、ambi.ai、reddit.com 各存一次、断网打开和原网页对照，第一屏一样，没有页面报错，文件 2–16 MB。
  - 复刻整站：本机测试网站 21 项全过（接口数据、POST、跨域脚本和图片、懒加载、跳转、三页互相链接、没录的页、统计地址被挡）；anthropic.com、aside.com、ambi.ai、hark.com、apple.com
    录下来断网回放，网站自己的脚本都在运行，没有页面报错，回放的页没有请求漏到网上。openai.com 在无界面的测试浏览器里第二次访问一律给人机验证页，没能录成（见下面「要真人做的」）。
  - 用 AI 复刻：本机测试网站一轮就和原网页对上（差 0%）；aside.com 见 `work/page-capture/out/ai-*.json`。用的是 magpie 里的 `claude/claude-sonnet-5-5`。
  - 都是用测试版（标识 `app.captae.dev.page`、测试数据目录、窗口藏着）走的插件 → 宿主 → 桌面端 → 素材库，没有碰正在用的 Captae 和浏览器。
    `cargo test`、Windows 交叉编译检查、`tsc`、`i18n.py check --strict`、素材库演示构建的 47 + 11 项检查都通过。
- 要真人在真浏览器里做的：碰到 Cloudflare 人机验证的网站（openai.com）复刻一次，在录制窗口里完成验证，看它接着录下来；在自己的 Chrome 里装插件把三个功能走一遍
  （录制窗口、「正在调试」横条、AI 复刻截图时会闪一下的小窗口）。
- 已知做不到：存网页存不下还没滚到的、无限滚动的下半截和关着的 Shadow DOM；复刻整站回放不了 WebSocket、别的网站的 iframe（挡掉）、依赖当前时间或登录后实时数据的内容、
  没录到的交互、录完关窗时还没下完的请求（视频边放边读的、机器很忙时一次几百个并发请求里最后几个）和超过 50 MB 的视频；AI 复刻只做一页、只出静态 HTML / CSS，WebGL、视频只能放封面或色块。
- 发版前审查修的（2026-11-28，分支 `t3/fix-page-capture`，做法都写进了 DESIGN 第 3、8 节）：
  - 宿主读到坏消息（半个 emoji 写成的 `\ud83d` 转义、超过 8 MB）不再整个退出：回一条错误、接着读下一条；插件交出去的字符串先 `toWellFormed`、按码点截；旧版录的清单照样打得开。
  - 复刻整站收尾没成（录的时候 Captae 退出、更新重启了）不删录到的：卡片「还没放进素材库」，「打开 Captae 并放进素材库」重交、「不要了」才删，没人管的一天后由宿主删。
    放进素材库改成桌面端先回话、后台挪文件、插件每秒再问（同一个会话问几次都回同一个编号），保存位置在另一块盘上、要复制很久也不会被 120 秒超时判成失败。
    存网页交给 Captae 没成、改存下载文件夹时删暂存；取消以后才到的块不再把暂存建回来。
  - 插件查重（「这个视频下载过了」）不认存下的网页、复刻的整站。
  - 回放服务加访问令牌：入口地址换 HttpOnly、SameSite=Strict 的 cookie，不带的一律 403（这台电脑上别的程序、别的账号读不到录下的私密页面）。
    素材库「在浏览器中打开」「预览 AI 复刻的工程」、插件的「打开」、AI 复刻页都改成带令牌的地址。
  - 再跑「用 AI 复刻」时已有的 `project/` 整个移进废纸篓（页面上先说一句），不再不打招呼清空。
  - 录同站网页不跟退出、注销、退订、删除这类链接（路径、参数、链接文字一起看，MediaWiki、phpBB 的写法也拦）。
  - 录下的文件名避开 Windows 保留设备名（`nul.js` → `_nul.js`）。magpie 地址只写端口时宿主不再崩，IPv6 地址加方括号。
  - 素材库「打开定格版」按真有的文件给，第一页没存成就不出这个按钮。
  - 回放里的视频放得出来了（原来 mp4、webm 都是 MEDIA_ERR_SRC_NOT_SUPPORTED）：Service Worker 转 Range，回放服务按 Range 回 206 + Content-Range。
  - 实测（测试版标识 `app.captae.dev.fixpage`、测试数据目录、窗口藏着，Chrome for Testing 无界面，AI 复刻只连本机的假 magpie）：脚本和记录在维护者本机 `work/fix-page-capture/`。

## 网页上的原生下载按钮、帖子对应、字幕（2026-11-28，分支 `native-buttons`）

计划、设计稿、每一步的测试结果在维护者本机 `work/native-buttons/`（`PLAN.md`、`design/`、`test/`）。做法写在 DESIGN 第 6、8 节，动效在 MOTION 配方 l。

- **按钮放进网站自己的那一排**：YouTube（看视频页点赞左边、Shorts 右边那一列）、X（操作栏书签和分享之间，视频帖和图片帖）、小红书（互动栏评论和分享之间，视频和图文笔记）、B 站（转发后面）、
  TikTok、抖音、Instagram、Facebook（视频旁边那一列分享下面；Instagram 帖子下面那一排分享后面）。样子照旁边的按钮，有它的视频不再出浮动按钮组；找不到那一排时浮动按钮组照旧。
  按钮上显示「下载过了」和进度环。工具栏面板的开关改叫「在网页上显示下载按钮」（两种按钮一起管）。
- **帖子和视频精确对应**：每个网站一个站点模块（`extension/lib/sites/`），视频一律按它认出来的帖子交给 Captae，不用标签页的网址；菜单打开时拿下载引擎读回的编号（`ProbeInfo.id`）比一次，
  对不上、认不出都不下并说明。验收：Aside 里登录过的真网页上，YouTube、B 站、X（视频帖 38 条帖子、图片帖 11 条）、小红书、TikTok、Instagram、Facebook、抖音都对上，没有一条下错。
  注意：只有 X 是真的拿两个来源的编号比（封面里的媒体编号 vs 帖子地址）；别的网站交出去的地址和比对用的是同一个编号，靠的是认帖子认得准，见下一节和 DESIGN 第 8 节。
- **YouTube（和别的 yt-dlp 读得到字幕的网站）直接下字幕**：菜单里的「字幕」一节，只下那一条、存成 SRT；设置里填了「AI 模型」时多一条「翻译成（界面语言）」。桌面端下载页列着这些字幕任务。
  素材库「生成字幕」取网站字幕也改成先读列表、只下一条（原来一次要三种语言的全部变体，YouTube 常回 429）。
- **小红书图文、X 图片帖下原图**：菜单「全部 N 张原图」（打成 zip）和单独一张，存到浏览器的下载文件夹。小红书原图是 HEIC 时换成同尺寸的 JPEG。
- 另外修了：小红书、抖音的播放器一直改时间文字，插件扫不到新出现的视频（弹窗里没有按钮组）；菜单开着时按 Esc 会把小红书的笔记弹窗也关掉；B 站老视频的菜单列出 1×1 的「封面图」。
- **测试**：`cargo test -p captae-core` 全过、`captae-desktop` 全过、Windows 交叉检查通过；测试浏览器（Chrome for Testing + 开发版插件 + 开发版宿主，测试版 Captae 标识 `app.captae.dev.nb`、数据 `work/tmp/nb-home`）里
  M0–M4 的测试见 `work/native-buttons/test/out/final.log`。
- **登录过的浏览器里实测**：在 Aside 里临时换成开发版插件（测完换回正式版）看了 X、Instagram、Facebook、B 站、YouTube、小红书、抖音，按钮都在分享旁边、认的帖子对（只看、没下载）。
  抖音弹窗里的视频要配合 4bcfc52（桌面端在看不见的网页里读抖音）才读得到清晰度，测试版里实测通过。
- **没测到 / 没做的**：B 站的 CC、AI 字幕（要登录；AI 字幕的代码 `ai-zh` 的处理只有单元测试，见下一节）；TikTok 在 Aside 里没登录，登录后的推荐流没看；Facebook 信息流里的视频帖子还是浮动按钮组；X 一条帖子几个视频、
  实况图的视频没碰到；「在访达中显示」字幕只测了拒绝那一半（真点会在屏幕上打开访达）。其他 6 种语言的译文还没补（`i18n.py check --strict` 发版前要齐）。

## 原生下载按钮的发版前修复（2026-11-28，分支 `fix-native-buttons`）

上一节那块做了独立审查，修了 8 条。测试脚本、截图、记录在维护者本机 `work/fix-native-buttons/test/`（测试版标识 `app.captae.dev.fnb`、数据 `work/tmp/fnb-home`）。

1. **多视频帖子「发给 AI」**：原来比对过也还是交整条帖子，下载任务停在「选条目」，一定失败、还留下一条任务。现在插件把认出来的那一个带过去（`ShareOpts.playlist_item`），
   操作栏的按钮（管整条帖子）菜单里不给「发给 AI」，认不出是哪一个不发；Captae 那边没带第几个、读回列表时取消那条任务、说明原因。
2. **除了 X，别的网站「对不上就不下」不起作用**（地址和比对用同一个编号）：改成认不准就当认不出。Instagram、Facebook 的 Reels 按网址认时要正中、网址稳定 0.7 秒、在播，再比时长；
   Facebook Reels 和信息流那一排 Reels 从视频自己身上取编号（`data-video-id`、包着视频的链接）；Facebook 信息流只认帖子头上的链接；Instagram 信息流帖子里有两个不同编号时认不出；
   TikTok 那一列不在格子里、正中那一格还没稳定时菜单说「视频还在切换」。哪些网站比编号、哪些靠认帖子写在 DESIGN 第 8 节。
3. **Linux 上中文长标题的字幕存不下**：`safe_name` 同时按 150 字节截（不切开一个字），拼后缀再用 `fit_name` 截一次。
4. **B 站 AI 字幕**（`ai-zh`）显示成「ai（ZH）」、排序和「翻译成」出错：取语言前去掉 `ai-`，算自动生成。
5. **B 站 av 号地址永远「没对上」**：av 号按公开的换算算出 BV 号再比。
6. **Instagram 原声页认成「audio」**：编号后面不能再跟一段路径，排除 `audio` 这类。
7. **原生按钮 busy 在深色底上看不见**：进度环的点和底圈跟着按钮的字色。
8. **字幕任务快结束时闪「正在翻译字幕…」**：任务自己报说明（`TaskStatus.note`），界面照着显示。

- **测试**：`cargo test -p captae-core` 全过（加了多视频发给 AI、文件名字节、B 站 AI 字幕、字幕任务说明的测试）；Windows 交叉检查通过；Docker 的 Ubuntu 22.04 里核心库单元测试 273 过、2 个没过（`engine::remux` 的 `fmp4_segments`、`fmp4_separate_audio`，容器里 apt 的 ffmpeg 4.4.2 的问题，改之前的代码一样没过），这次加的 6 个都过；`node --test scripts/test-extension.mjs`（新加，站点模块的规则）全过；
  `i18n.py check --strict` 通过。测试浏览器里作者的 M1 6/6、M2 14/15（没过的是小红书图文笔记那一步脚本点不到信息流封面，和原来一样）、M3 9/9、M4 15/15；
  针对性检查 `fix_checks.py`：B 站 av 号页（改之前没对上、改之后对上）、本机模拟的 X 多视频帖子（x.com 指到本机 HTTPS 测试页 + 假的 yt-dlp，只下第 2 个、整理好；读不出不发；不带第几个时 Captae 报原因、不留任务）、
  字幕任务说明、深色底 busy（YouTube、X、TikTok 改之前改之后截图对照，`out/fix-dark-compare.png`）、TikTok 推荐流刚换视频就点。
- **Aside 里登录过的真网页**（只注进站点模块、不点下载，自己开的标签页用完关掉，`aside_owner.py`）：Instagram Reels 快速往下滑 91 次读取，改之前认错 1 次、改之后 0 次（刚滑的那一下认不出，稳定后认对）；
  Facebook Reels 改之后 160 次全对（编号取自 `data-video-id`）；Facebook 信息流那一排 Reels 改之前认错 1 个、改之后 0 个（下载引擎读回的时长和网页上的一致）；
  Instagram 原声页改之前认成「audio」、改之后认不出；TikTok 推荐流（Aside 里 TikTok 没登录，点它自己的「观看下一个视频」换）换完 0.09–0.72 秒标「还在切换」、之后对上，没有认错。

## 素材库分类（2026-11-28，分支 `library-categories`）

- 用户提的：素材库太乱，接 AI 模型分类，用户自己填密钥（BYOK）。调研、实验和两次真模型整理的结果在维护者本机 `work/library-categories/`（`RESEARCH.md`、`live-run-1.md`、`live-run-2.md`）。
- 做了什么（做法见 DESIGN 6.1）：每条素材最多一个分类，外加 AI 标签；素材库顶栏「用 AI 整理」→ 说明发什么、发给谁 → 整理 → 看结果、改名、合并、不要某一类 → 确认才写库；
  侧栏多了「分类」一组（最多 8 个，加「未分类」），筛选菜单、详情「信息」、多选工具条里都能放进分类；新下载的自动放进已有的分类，转换、剪辑出来的跟着原素材；
  用户亲手放的 AI 不再动。设置里原来的「字幕翻译」改成「AI 模型」一组（预设、测试连接、能不能看图、两个开关），字幕翻译和分类共用；密钥挪到 `secrets.json`（600），界面拿不到。
  AI 助手多了 `library_categories`、`library_set_category`，`library_query` 能按分类筛。
- 测试：`cargo test -p captae-core` 251 个单元测试全过（分类的增删改、合并、旧库加列、AI 标签、密钥文件、模型接口的各种回复、整理和归类的整个流程用假的 OpenAI 兼容服务测）；
  DeepSeek `deepseek-flash` 整理维护者真素材库的副本两次（共约 0.008 美元），第二次 45 条分成 5 类、没有留在未分类的；演示构建上点过一遍、截图（`work/library-categories/shots/`），没有页面报错。
- PR #1 自动审查（Codex、Devin）的意见逐条看过（11-28）：确认一次写进一个事务、出错时整理结果还留着；迟到的归类结果和分类核对后再写，分类编号不重复用；归类、提分类的回复格式不对算失败，不清掉原来的分类；模型多给的类只要前面的；看图测试按 `color` 判断；地址换成另一家时密钥清掉；整理前的说明写上会发字幕开头；不加密的远程地址给提示；下载页移除失败的任务时删掉下到一半的文件。不是问题的几条（服务器文件名带路径、恢复队列中途退出、HLS 不写偏移的字节范围）在代码里有处理。
  新加的两句界面文字只有英文译文，其余 6 种语言等发版前统一补（`i18n.py check --strict` 现在不过）。
- 没做的：真窗口里没看过；7 种语言的译文是 AI 翻的；从 X 时间线下的视频入库时标题是「主页 / X」、帖子文字没存（插件那边的事，影响搜索和分类，没在这一轮做）；
  手机端（`apps/ios`、`apps/android`）的素材库还没有分类（`captae-remote` 的 `/v1/library` 没加分类参数）。

## 只下一段（2026-11-29，GitHub issue #4）

用户在 issue #4 里要「片段下载」。做法见 `docs/DESIGN.md` 4.9：桌面端输入框「+」›「只下一段…」填开始、结束时间（不做读完信息后拖把手，用户选的是填时间），AI 助手 `download` 加 `start` / `end` / `precise`，命令行 `--section 1:23-4:56 [--precise]`；插件面板没加。
网页视频用 yt-dlp `--download-sections` 只下这一段，直链和 M3U8 整个下完再截。只下了一段的素材标 `clip`，不算这个链接「下载过了」。
- **测试**：`cargo test -p captae-core`（289 个单元测试 + 端到端，含新加的 `section_download`）、`-p captae-cli`、`-p captae-mobile` 全过；Windows 交叉检查通过；`tsc`、演示构建、`i18n.py check --strict` 通过（8 种语言的词条都补了）。
  Docker 的 Ubuntu 22.04 里核心库单元测试 286 过、2 个没过（还是 `engine::remux` 那两个，容器里 ffmpeg 4.4.2 的问题）；端到端测试在容器里网页那一步过了，直链那一步和原有的 `end_to_end` 一样挂在容器里 apt 的 aria2 1.36 不认 `--no-want-digest-header`（和这次无关）。
  演示构建的截图在 `work/shots/section/`（脚本 `work/clip/test/section_shot.py`）。
- **没做**：插件面板里填时间；手机端导入从电脑传来的片段时不带 `clip` 标记；演示数据的译文表（`mock-i18n.json`，维护者本机用 Gemini 生成）没重新生成，演示版换成别的语言时「只下 …」那几个字还是中文。
- **要在真机上看的**：真窗口里的弹层、真 YouTube 链接只下一段——2026-11-30 在三个平台的真机上都测过了，见「0.4.0 发版前的测试和修复」。

## 登录窗口：通行密钥、密码填充 → 在浏览器里登录（2026-11-29）

用户：「登录页面不支持通行密钥，还有密码填充也有问题」，密码填充是「点密码框什么都不弹」；用户选了「在浏览器里登录」。
原因（DESIGN 5.1 最后一条）：macOS 只给浏览器开放通行密钥和「密码」App 的自动填充，Captae 的内嵌网页修不好。
做法（DESIGN 5.2）：登录窗口工具条加「在浏览器里登录」，Captae 用装了插件的浏览器打开插件的过渡页 `popup/login.html#<令牌>`，
在浏览器里登录好，插件把这个网站的 cookies 交回来写进登录存储（有登录规则的网站自动结束、把主窗口拿到前面；其他网站点「完成」时写）。
改了核心库（`login::Handoff`、本机接口 `/v1/login/*`、宿主 `login-begin` / `login-cookies`、`hello` 的 `caps`）、桌面端（`login.rs`，Windows、Linux 写 cookie 的函数改成正式的）、
工具条（三种样子）、插件后台和新的过渡页，8 种语言的词条、README 中英、DESIGN 5.1 / 5.2 / 11。计划在 `work/login-browser/PLAN.md`。
- **测试**：核心库单元测试 290 过、桌面端 16 过；Windows 交叉检查通过；Docker 的 Ubuntu 22.04 里桌面端编译没有警告、测试 18 过，核心库相关的 48 过；
  `tsc`、演示构建（`&bar=browser|browser-other|noext`，中英德法、最窄窗口，截图 `work/login-browser/shots/`、`overview.png`）、`build:popup`、插件 `node --check` 和 `test-extension.mjs`、`i18n.py check --strict`、`quotes` 都过。
  真窗口：开发版（标识 `app.captae.dev.lb`，不显示窗口、`CAPTAE_TEST_NO_BROWSER`）+ Chrome for Testing（`work/login-browser/t_handoff.py`，12 项全过）：
  插件没来打招呼、哔哩哔哩（浏览器里没登录不动存储 → 种上假 SESSDATA 写进存储并结束、本来就登录着一报到就好）、本机测试网站（点「完成」写进去）、令牌不对、回到这里登录、10 秒没报到、日志里搜不到 cookie 的值；
  `t_cmdline.py`：浏览器开着时命令行和 `open -a` 交来的过渡页地址都能打开。
- **没测到**：真账号（Google 用通行密钥、B 站用密码管理器）在浏览器里登录一次再下载要登录的视频，要维护者自己试；~~真的从 Captae 里用 `open -a` 拉起 Chrome；Windows、Linux 真机~~（2026-11-30 都测过了，见「0.4.0 发版前的测试和修复」）。
- **已知**：Captae 刚打开、插件还没打招呼（最多 1 分钟）时按钮会先说插件没连上；Google 账号的会话 cookie 在 Chrome 里绑设备（DBSC）时，拿到 Captae 里可能用不久。
  窗口里本身还是用不了通行密钥和存好的密码（系统限制），网站先推通行密钥时要自己点「用其他方式登录」或者改走浏览器。

## 0.4.0 发版前的测试和修复（2026-11-30）

用户：「看看自上次更新以来现在有什么更新，之后给它们全面跑一次测试E2E 还有各个平台都要安排上，合并一下，再发一个 release」。
计划和逐步记录在维护者本机 `work/release-0.4.0/PLAN.md`（Devin 说明 `devin/*.md`、回报 `devin/*.out`、证据 `devin/ev-*`、日志 `logs/`）。

- **0.3.0 以后的更新**：aria2 从源码编（issue #3）、只下一段（issue #4）、在浏览器里登录（原来没提交，1250a14）；issue #3 的第二个问题（语音识别模型下不了）没人修——
  macOS 15 的系统 Python 3.9 只装得上 huggingface_hub 1.8.0，它给进度条多传 `name`，修了（19f42ed）。版本号 0.4.0。PR #2（外部贡献者改 README 一个词）CLA 没签，没合。
- **独立审查**（`review/REPORT.md`）：中 3、低 8，修了 9 条（9da81f1）：只下一段「从 0 到超过时长」就是整个视频（原来存进 queue.json 下次打开任务会丢）、
  截不了 / 截失败时整个保存不标片段、浏览器登录写存储先记下原来的、写完回读核对、失败放回去，插件连上级域名的 cookie 一起取，
  迟到的 LOGIN_GONE 不停新一轮，10 秒没报到令牌留着（浏览器冷启动慢），日志不记令牌，弹层两位小数。没改的：Chrome 多个用户资料（发布说明已知情况）、macOS 11 收到更新打不开（发布说明写了）。
- **三个平台真机**（Devin，装正式候选包）：macOS 26.6、Windows Server 2022、Ubuntu 22.04。安装、只下一段（桌面端弹层、直链、M3U8、命令行、MCP）、
  在浏览器里登录（真 Chrome；本机测试网站点「完成」、哔哩哔哩假 SESSDATA 自动带回、回到这里登录、令牌不对、Chrome 关着时拉起；Windows 另测了 Edge）、
  语音识别、直链 / YouTube 下载、暂停继续、退出不留进程、录直播、插件网页按钮（只下一段不算下载过了）、工具栏面板、插件拉起 Captae、素材库转换剪辑、卸载、AppImage。
  WebView2 的 AddOrUpdateCookie、WebKitGTK 的 add_cookie 第一次在真机上跑通。macOS 上 issue #3 那条路（系统 Python 3.9 + huggingface_hub 1.8.0）模型下完、字幕生成成功。
- **真机查出、修了的（15c805f）**，都不是这次新改出来的：
  - Windows 没装微软 VC++ 运行库：`import onnxruntime` 报 DLL load failed，转文字时 ctranslate2 建模型直接崩（access violation，什么都不打印），界面只说「语音识别没有完成」。
    现在装完组件先试运行，起不来不说「可以用了」；转文字失败时 Windows 上再试一次、认出缺运行库给下载地址（装 vcredist140 后要重开 Captae 才好）。
  - 转文字时 stderr 接了管道没人读（警告多了会把进程卡住）：现在一直读，失败带最后一行原因或退出码。
  - Ubuntu 没装 python3-venv：`python3 -m venv` 照样建出没有 pip 的环境（退出码成功），报 No module named pip，装好 python3-venv 后还一直用坏环境。现在查 pip，没有就删环境、提示装 python3-venv。
  - uv 在 ~/.local/bin 放的 python3.12 是链接，用链接建的环境找不到标准库（维护者 Mac 上发现）：建失败时换真路径再建一次。
  - 手动跑的 `crates/captae-core/tests/whisper_live.rs`：真装组件、下 tiny 模型、转一段话。
  - Ubuntu 没装 python3-venv 时 `python3 -m venv` 有时退出码 1、目录留着，「请装 python3-venv」打在 stdout 上（原来只看 stderr，第一次点安装只说「建 Python 环境失败：」）：
    建失败时删目录、stdout 和 stderr 一起看（7f37eff，测试 failed_venv_leaves_nothing_behind 在 Docker 的 Ubuntu 22.04 上跑）。
- **第三轮**（15c805f 的包）：Windows 没装 VC++ 运行库时点安装，提示「缺少微软的 Visual C++ 运行库，装上以后重新打开 Captae 再试」和下载地址，不显示 Ready；
  装 vcredist140、重开后装好，speech.wav 和视频都转出字幕；只下一段、浏览器登录、直链下载冒烟都过。Linux：提示装 python3-venv、装好后一次装上，直链 / 网页下载过。
  Linux 上转文字 Devin 加不进本机文件，改在 Docker 的 Ubuntu 22.04 里用 whisper_live 真装真转过了（Python 3.10.12）。
  Linux 上 L3/L4/L6/L7、暂停继续、插件按钮、AppImage 加载插件没在这一轮真机上测：那台 Chrome「加载已解压」的 GTK 文件框没法自动操作；这些逻辑三个平台共用、
  macOS 和 Windows 真机过了，Linux 自己的部分（add_cookie、打开浏览器）第二轮 L2 过了。
- **测试环境的事**（不是 Captae 的问题）：Devin 有一台 Ubuntu（Xtigervnc + KDE）XTEST 鼠标点不中任何窗口，换了一台；apt 装的正式版 Chrome 158 在那台上装不了解压的插件，改用 Chromium / Chrome for Testing；
  archive.org、Devin 的网速太快，暂停测试改用测试工具里的限速服务（`work/release-0.4.0/devin/kit/captae_test.py slow`）；Blender 的 Big Buck Bunny 直链 404 了。Devin 附件上限约 150 MB 以下，安装包切成 45 MB 一块传。
- **没改的小毛病**：只下一段「开始超过时长」归成 unknown 错误码，命令行「下一步」写「没认出是什么问题」（15 个错误码界面 / 插件 / AI 共用，为这一句加新码牵动大）；
  正式版桌面端编译有 2 条 unused_mut 警告（只在正式版，app_update.rs:405、remote_cmds.rs:26，0.3.0 就有）。
- **还是要维护者自己做的**：真账号（Google 通行密钥、B 站密码管理器）在浏览器里登录一次再下要登录的视频。

## issue #5（烧进画面的中文成了方框）和更新说明（2026-11-30，跟 0.5.0 一起发）

用户：「这个修一下吧。之后从下个版本开始，在应用更新前就可以看到更新内容，更新完后也会显示一下有什么内容吧」；定了跟 0.5.0 一起发、现在只写代码和测试、不在 issue #5 下回复。
提交 8fa7f44、76d4cb9、830bd1d。计划和记录在维护者本机 `work/whats-new/`（`PLAN.md`、截图 `shots/`、Devin 说明和证据 `devin/`、实测脚本 `real-test.py`）。

- **issue #5**：Captae 烧字幕不指定字体，libass 用 Arial，中日韩的字靠系统补字；macOS 上 CoreText 先给系统私有目录的 `PingFangUI.ttc`，libass 打不开，
  有的电脑接着找得到下载好的苹方，有的找不到，字就成了方框。现在 SRT / VTT 里有中日韩文字时直接指定系统自带的字体（做法和字体表见 DESIGN 第 6 节字幕），
  Linux 上系统没装中日韩字体时先报「先装 fonts-noto-cjk」、不烧。三个平台实测（Devin，用 0.4.0 包里的 ffmpeg 手动烧中日韩，不指定 vs 指定）：
  macOS 26.6 原样复现了方框（中文），指定后正常；Windows 不指定也不出方框（DirectWrite 会补），指定后中文用雅黑（原来补成正黑 UI）；
  Ubuntu 没装中日韩字体时两种都是方框，装了 fonts-noto-cjk 后指定的各用各的字形（不指定的中韩都补成日文字形）。Docker 的 Ubuntu 里装字体前后各真烧了一次。
- **更新说明**：每个版本一份 `apps/desktop/release-notes/<版本>.json`（8 种语言）。更新前（「重新打开」前的弹窗、设置 › 关于）显示新版本的说明（来自 latest.json 的 `notes`，发版脚本从这个文件生成）；
  更新后第一次打开弹「已更新到 x」（应用里打包了各版本的说明，跳过的版本也列出来）。做法见 DESIGN 15.3、15.6。
  演示构建截图（中英德日法、最窄窗口）；开发版真后端（`work/whats-new/real-test.py`，假的本机更新服务）4 项过；`i18n.py check --strict` 也查说明文件。
- **发 0.5.0 时要做的**：`apps/desktop/release-notes/0.5.0.json` 里现在是这两条，0.5.0 其他功能做完往里加（8 种语言、条数一样），再照「公开发布」那一节发。
  0.4.0 的 Captae 不认新的说明格式：0.4.0 的用户更新到 0.5.0 时，更新前还是只看到版本号，更新后能看到说明；从 0.5.0 往后的更新，更新前也看得到。
- **待查**（0.4.0 发布后的真更新测试里看到的）：Linux AppImage 上浏览器插件没自己跟到 0.4.0，Devin 手动点了刷新；Windows、macOS 都是自己跟上的，
  插件每分钟才打一次招呼，截图看不出 Devin 等了多久，可能只是没等够。下次有 Linux 真机时装着插件更新一次、等两分钟看看。
  （2026-12-02 0.5.0 发版前 Linux 那台升级后什么都不碰，约 6 分钟自己跟上了：是没等够，不是 bug。）

## 参考 sdown 的几批（2026-11-30）

用户让看 kieranpatel191/sdown（Captae 0.2.0 的 AGPL 分支，只做了 macOS）有什么可以借的。只借思路、代码自己写（sdown 新加的代码没签贡献者协议，拷进来以后换不成 MIT，见 `docs/LICENSING.md`）。
调研、计划、设计稿、每批的实测脚本和记录在维护者本机 `work/sdown-ideas/`（`RESEARCH.md`、`PLAN.md`、`PLAN-DETAIL.md`、`design/`、`test/b*_real.py`）。用户选了下面 8 批，第 6 批（语音识别换 whisper.cpp）不做。

- 第 1 批 下载输入框（1d6b00a）：分享文案里取链接、几条一起下、「素材库里已有」、链接带时间点预填「只下一段」、下完那一行「生成字幕」。
- 第 2 批 逐句字幕（585d26e）：`cues` 表 + FTS5 trigram，搜到字幕里的话列出哪一句、第几秒，剪出这一句、几句拼成一段；MCP `search_cues` / `get_cues`，命令行 `captae cues`。DESIGN 第 6、7 节。
- 第 5 批 MCP 提示词模板和资源（9243c10）：由用户自己的 AI 来跑，Captae 不花额度。DESIGN 第 7 节。
- 第 3 批 拖进来、复制文件（dea42b5、54d5514）：asset 协议只放行拖进来的那几个文件；Linux 上从网页拖链接时主窗口不跳过去（`drag_link::nav_guard`）。
- 第 4 批 双语字幕、显卡编码（ec88504）：DESIGN 第 6 节字幕、「显卡编码」。
- 第 7 批 图集（805e4f7、faa400c）：桌面端下小红书图文、抖音图集，实况图存成苹果的实况照片。DESIGN 4.10。
- 第 9 批 微信视频号（c0327ff）：只做分享链接，借用户在 Captae 里登录的元宝解析，ISAAC64 自己写。解密属于绕过技术保护措施，用户知道后决定要做（`work/channels/RESEARCH.md` 第 6 节）。DESIGN 4.11。
- 第 8 批 订阅（3c54307）：侧栏新的一页，每 6 小时查一次。DESIGN 4.12。
- 测试：每批都在 Mac 隐藏测试版上实测（共 54 项）、Docker Ubuntu、Windows 交叉检查，单独审查过。Devin 在 Windows、Linux 上测过第 3、4、7 批（805e4f7），Linux 拖链接的问题就是那次发现的。
- 测试开关 `CAPTAE_TEST_XHS_ORIGIN`、`CAPTAE_TEST_CHANNELS_ORIGIN`（把小红书、元宝的接口改到本机假服务）只在调试版里（0.5.0 发版前 Windows 打包检查发现原来正式版里也有，改了）。
- 没做的：真的拖出到剪辑软件（三个平台的原生拖拽要另外调研）；⌘K、菜单栏、空闲时自动转写；抖音验证后留 10 分钟详情（会打断验证）。

## 0.5.0 发版前的测试和修复（2026-12-02）

用户：「把我们目前的这些更新总结一下，之后全面跑一次 E2E 测试，之后把现在两个 PR 都合进来，之后发版」。计划和逐步记录在维护者本机 `work/release-0.5.0/PLAN.md`（日志 `logs/`、审查 `review/REPORT.md`、Devin 说明 `devin/`）。
用户定的：Devin 三台都用（候选包 + 发布后真更新）；真账号由用户在看得见的开发版（`work/release-0.5.0/joint.py`，标识 `app.captae.dev.joint`）里登录元宝小号和小红书，我来测。

- **合进来的**：公开仓库 `main` 上维护者改的两次 README（README 英文版同步了徽章和 star 历史图）；外部贡献 PR #7（liuxiaoyusky，B 站完整下载按 8 MiB 分块请求，避开 HTTP 567）、
  PR #9（iF2007，X「做成图片」最多 20 张、填满 / 原比例、记住浅深色，关 issue #8），两位都签了贡献者协议，用合并提交保留作者的提交。做法写进 DESIGN 4.1、第 8 节。
- **独立审查**（`review/REPORT.md`）：高 0、中 3、低 5，都改了（59f3f1f）：X 引用了别的帖子的帖子页上「做成图片」做成被引用的那条（真 X 上确认：主帖第一个帖子链接是引用帖外层那个），
  `postId` 改用站点模块的 `note`；PR #9 补的图按网页顺序、6 路、超过 4 张取 `name=medium`；烧字幕选字体按数量判断，「・」「ー」只算标点（中文译名里一个「・」会选到日文字体、缺简体字）；B 站录直播不分块。
- **打包时查出来的**：
  - 全新的编译目录里 release 编不过：设了 `MACOSX_DEPLOYMENT_TARGET`（12 及以上）时，strip 过的过程宏动态库在 Xcode 27.2 / macOS 27.2 上加载不了（mis-aligned LINKEDIT string pool）。
    主目录的 `target/` 一直复用 11-24 没设部署目标时编的过程宏，所以 0.4.0 没碰上。`Cargo.toml` 加 `[profile.release.build-override] strip = false`（bc29aee）。
  - 正式版里留着两个测试开关（见上一节），Windows 打包检查拦下（c0e5ff6）。
  - 订阅页弹层的提交按钮借用侧栏「订阅」词条，英文是名词（3a726d0）。
- **测试**：本机全套检查（`run-checks.sh`）、Docker Ubuntu 22.04（核心库 345，2 个 `engine::remux` 老问题）、各批实测 54 项和更新说明实测（改成从 0.4.0 升 0.5.0）都在候选分支上重跑过；
  PR #9 在 Chrome for Testing 里对真 X 帖子 11 项（`t_pr9.py`）；PR #7 用候选分支的命令行真下 B 站公开视频三次（这台电脑碰不到 567）。
- **和维护者一起实测**（看得见的开发版 `joint.py`，维护者登录元宝小号）：视频号接口现在回的是新样子 `data.feedInfo`（直接给 H.264 / H.265 地址、没加密），原来的代码只认 `data.object`，
  两条真链接都报「元宝的解析方式变了」；改成新旧都认、取 H.264（3ba8adc），两条都下完、完整解码过。小红书维护者不登录，抖音图集没去验证，这一版这两样没用真账号测过。
- **Devin 三台真机**（候选包，说明和证据在维护者本机 `work/release-0.5.0/devin/`）：每台先装 0.4.0 再盖 0.5.0，「已更新到 0.5.0」只弹一次、数据设置都在；各批新功能、issue #5、PR #7、PR #9、回归、卸载、AppImage 都过了
  （Linux 上界面「只下一段」弹层的时间框、X 操作栏的点击是那台机器的自动化点不准，macOS、Windows 都过）。插件跟着换：Linux 那台什么都不碰约 6 分钟自己跟上，上面「待查」那一条可以划掉。
  查出来、修了的（都不是这一版新改出来的）：
  - Windows 手动运行新版安装程序、选「先卸载旧版」报「Unable to uninstall!」：安装钩子 `stop-helpers.ps1` 把原地运行的旧版 `uninstall.exe` 也结束了。现在跳过自己往上的进程和卸载程序（b40abfa）；
    0.4.0 的卸载程序里还是旧脚本，从 0.4.0 手动升级还会碰上（发布说明写了改选「不卸载」），应用内更新不走这一步。
  - 下到一半退出再继续，保存位置里有同名文件时另起新名字从头下（dfb1f09）；同名的两个直链任务同时在列表里时第二个接着写第一个的半截文件（9bea488）。DESIGN 4.1。
  - 下完写的大小是下载中偏大的预估（YouTube 743 MB 实际 173 MB，dfb1f09）；同一个链接再下一次时 yt-dlp 直接用已有的文件、记录里什么都没写（b40abfa）；重开后暂停的任务写「已下载的 0 MB 会保留」（a14fdee）。

## 1.0（2026-12-03 — 12-05，本地分支 `rc/1.0`，还没发版）

用户给了七块：A 自己部署的网页版、B 手机和 iPad（含 iPhone Duo）、C 搜索（台词和画面合在一个框里）、D 预览和简单剪辑、E Captae Engine、F 安全、G 动效。
用户定的（2026-12-03）：全部做完一次发 1.0，中间不发版；Cloudflare Containers 的原生一键 1.0 就做；iOS 先 TestFlight 再交 App Store，Android 在 GitHub 发 APK 并交 F-Droid，iOS 完整版（带 yt-dlp）不做；
可以用 Railway 的测试项目、Devin 三台真机、Claude Security 的全仓库扫描。每一次真的对外（推送、发镜像、发 Release、传 TestFlight、交审核、交 F-Droid）到那一步再单独问用户。
计划、进度、各块的说明和结果都在维护者本机 `work/1.0/`（`PLAN.md`、`PROGRESS.md`、`briefs/`、`spikes/s*/RESULT.md` 六项验证、`design/` 三组设计稿 210 张、`p1/`–`p5/` 下各块的 `RESULT.md`），不进仓库。做法写在 `docs/DESIGN.md` 对口的节里，下面只记状态。

### 分支和状态

- **`rc/1.0` 是本地的长期分支，从 `public-main` 的 8da32cc 开出来，比它多 172 个提交（第 5 阶段开工时的头是 604391e）。从来没有推送过，也没有发布过任何东西**：没有公开镜像、没有 Release、没有传过 TestFlight、没有交过商店。
  `public-main` = 公开仓库的 `main`，还是 0.5.0 的样子，万一要给 0.5.x 出修复从它上面做。
- **版本号还是 0.5.0**（四处都是），发版时才改，见下面「1.0 发版的顺序」。
- 做法：每块一个工作区和一份说明，做完由协调人核对、合进 `rc/1.0`，合完把整套检查重跑一遍。第 1 到第 4 阶段都合完了；第 5 阶段（收尾）第一批 2026-12-05 开工，同时在做的是
  另外 6 种语言的翻译（桌面端、核心库、插件；iOS；Android）、文档（这一节就是）、桌面端和网页版的动效全量评审。还没开的：手机端的动效和大字号、候选版上的全仓库安全扫描、Devin 三台真机、发版。
- 最近一次全套检查（合完手机端发布准备以后，2026-12-05）：七个 crate 的测试全过（核心库 511、接口 10、桌面端 17、手机端 25、遥控库 22、服务器 31 + 1 + 1），编译 0 警告，Windows 交叉检查、`cargo deny check`、
  `gen-licenses.py`（重新生成没有差别）、`tsc`、正式 / 演示 / 网页版 / 面板四种前端构建、插件测试 17 条、`events.test.mjs` 16 条、`edl.test.mjs` 6 条、`i18n.py check`（英文齐）都过；手机用的 Rust 核心和两个 App 在主目录里重编过（只编译）。
  Docker 的 Ubuntu 22.04 里核心库还是只剩 `engine::remux` 那两条老问题。

### 七块各自做成了什么

- **地基：后端接口只做一份**（DESIGN 第 16 节）。Tauri 命令里的逻辑搬进核心库的 `ops/`，上面一份 HTTP + WebSocket 接口 `crates/captae-api`，三个入口共用：桌面端（进程内）、局域网的手机（`captae-remote`）、公网的服务器（`captae-server`）。
  权限表里进接口的 68 条、不进接口的 49 条，合起来等于桌面端全部 117 条命令（测试会数）；手机能调的 14 条。订阅的定时检查、补归类、补逐句字幕三个后台循环也搬进了核心库。
- **A 自己部署的网页版**（DESIGN 第 17 节，`docs/DEPLOY.md`）。`crates/captae-server`：认领码、通行密钥、恢复码、可选的访问密码、会话、限速、给插件和手机的设备令牌；界面是同一套 React，换成 HTTP 的 bridge（`npm run build:web`）。
  镜像 `default` 和 `full`（带语音转文字和搜画面）两种、amd64 和 arm64 两个架构，带中日韩字体；`deploy/docker/`（compose 和四份示例）、`deploy/railway/`、`deploy/cloudflare/`（一个 Worker 加容器，素材库用 Litestream 经 Worker 复制到 R2，不用建任何令牌）。
  下完的文件可以存到 S3 兼容的对象存储（自己写的客户端）；服务器模式下设置、队列、登录状态都收进素材库那一个 SQLite。浏览器插件能连自己的服务器（两边核对配对码）、把某个网站的登录状态交上去；手机能配服务器（只认 https）。
  实测：本机容器里端到端本地卷 76 步、MinIO 88 步、本机 `wrangler dev` 86 步、插件连接全过程 49 步、网页版每页点一遍 937 处没有被拒的命令；Railway 测试项目上整条走通；真的 Cloudflare 账号上三轮（休眠再唤醒 20 次数据一致，唤醒 1.4–9.7 秒），每轮都删干净。
  和计划不一样的：登录状态和 cookies 从一开始就存在库里（不是文件）；界面放目录里、不编进程序；存下的网页用 `Content-Security-Policy: sandbox` 给；网页版放开了放大后的预览和剪辑页（设计稿里网页版没有「放大」）；Railway 用的是 `railway.ts`（`railway.json` 那一套 Railway 已经弃用）。
  没做的：复刻整站在服务器上的回放（要另起一个源才安全）、截一帧、多用户、网页版的「AI 助手」页（藏掉了，服务器不开远程 MCP）、Deploy 按钮（要先有公开镜像；Railway 的模板只能在它的控制台里建）。
- **B 手机、iPhone Duo、iPad**（DESIGN 第 18 节）。iOS：iPhone、iPhone Duo（合上、展开、半折各自的版式，开合不丢状态）、iPad 的大屏布局；电脑上的素材边下边播、逐句字幕、搜台词和画面、分类、只下一段、剪辑页（电脑上的素材交给电脑导出，本地素材用 AVFoundation 无损导出）、
  笔画识别（划一道删一句、圈住几句选中）、Live Activity、配对自己的服务器。Android 跟上同一套协议（手机竖屏）：播放器用 Media3，MKV 直接放；配对服务器。新 App 连真的 0.5.0 电脑端实测过（老功能照常、1.0 的入口不出现）。
  发布准备：两个 App 的版本号跟着仓库根 `Cargo.toml`、iOS 隐私清单和许可页、Android 发布签名从仓库外面读、release 开 R8、F-Droid 元数据、15 个错误码的说法。
  和计划不一样的：主从页不用系统的 `ArrangementView`（外屏横放时它只显示第一格），用自己读折痕区域的排布，`ArrangementView` 只用在剪辑页；系统播放器放不了的封装由电脑先照搬成一份 MP4 再边下边播（不是边读边换）；手机靠电脑报的能力清单决定出不出入口（不比版本号）。
  没做的：Android 的剪辑页和大屏布局（计划里 Android 这一版只保证手机版式）；Live Activity 的推送（要服务器，是花钱和范围的事）；iOS 完整版；外屏当副屏；**签名的 iOS 归档**（本机的描述文件不含 App Group、没有发行证书，要维护者用账号生成）；
  **F-Droid 官方仓库照现在的样子进不去**（卡在 python.org 的 Android 预编译包和一个从 GitHub 分支取的 AAR），走哪条路要用户定。真机一次没测过。
- **C 搜索**（DESIGN 6.3）。一个框三组：标题和标签、字幕里说到的、画面相近的。画面用本机的 SigLIP 2 base（`ort` 在 CPU 上算，向量 int8 存进素材库），模型用到时才下载；后台空闲时建索引；MCP 加了 `search_frames`；两个字的中文词也能搜到字幕了。
  和计划不一样的：**int8 的模型只在 macOS 上算得对**，Linux、Windows 改用 fp16（约 785 MB，macOS 是 412 MB），另加模型自检（算不对就明说、不建索引）；**macOS 最低系统从 12.0 提到 12.3**（`ort` 的静态库硬引用了 12.3 才有的 libc++ 符号）；
  不用 CoreML；Linux、Windows 的安装包带 ONNX Runtime 的动态库；模型现在从 Hugging Face 上 `onnx-community` 的转换版下（钉了提交号和 SHA-256），计划里写的「自己导出、放自己的下载地址」没做，发版前问用户。
  没做的：计划里「维护者真素材库的副本上 30 条查询」的验收；中英以外 6 种语言各自的平均向量；批量截帧。
- **D 预览和简单剪辑**（DESIGN 9.4、6.2）。macOS 上播放器是 libmpv（自己从源码编进 `fetch-sidecars.sh`，一个 20.3 MB 的文件，原生画面层放在 webview 下面）：小预览、放大后的预览、剪辑页是同一个播放器，倍速、逐帧、字幕轨和音轨、音量、全屏、截一帧。
  剪辑方案（EDL）存素材库、不动原文件，桌面端、网页版、iPhone / iPad 用同一份；时间轴标很多段、按字幕删句子（核心库和界面各一份换算，共用 21 个例子）；导出无损 / 精确 × 拼成一条 / 各自导出。
  和计划不一样的：libmpv 是一个文件（依赖都静态链在里面），里面的 FFmpeg 是 LGPL 配置，整体按 mpv 的 GPL-2.0-or-later；**Windows、Linux 这一版照旧用 `<video>`**（套同一套控制条，原生层留到 1.0 以后）；右栏详情卡改成预览固定、下面的信息自己滚。
  没做的：画中画（libmpv 的画面是自己的 OpenGL 层，系统的画中画不认；做不做要用户定，建议 1.0 不做）；词级的剪辑、「只重新编码头尾」的智能剪切、「连停顿一起删」、MCP 的按方案导出。
- **E Captae Engine**（DESIGN 4.0、4.8）。站点解析有了统一接口（`crates/captae-core/src/sites/`），视频号、小红书、抖音、B 站分 P 各一个模块，yt-dlp 排最后；「下载引擎」改名 Captae Engine，设置里一张卡列出五个组成部分的版本和许可证。
  抖音离开桌面端也能读：命令行用附带的 deno 运行抖音网页自己的签名脚本（不给任何权限），macOS 和 Ubuntu 容器里各 10/10；无界面浏览器是退路（只认环境变量 `CAPTAE_BROWSER`）。
  查实并修了一个 0.5.0 就有的毛病：抖音图集在桌面端读不到（`/note/` 的网页不请求详情，改成 `/video/`）。没做的：站点解析的单独热更新、新站点。
- **F 安全**（DESIGN 第 3、4.4、8 节，`SECURITY.md`，`docs/DEPLOY.md` 第 12 节的威胁模型）。2026-10 那次扫描里还在的 10 条都修了，各有改之前不过的测试；内网地址检查（`net.rs`：服务器模式默认拦、桌面端默认不拦、插件交来的一律拦）；
  socks 代理下直链改用自带下载器（原来 aria2 和 ffmpeg 悄悄直连），要靠 ffmpeg 读网络的三步明确报错；代理密码不进状态、记录和报错；CI 加了 `cargo deny`、`npm audit`、Ubuntu 上的测试，Actions 钉了提交号。
  **还没做的：候选版上的全仓库扫描**（排在第 5 阶段第三批，开始前有一道必须用户当面点的确认）。这 10 条和抖音图集的修正 0.5.0 的用户现在也受影响，要不要给 0.5.x 单发要用户定。
- **G 动效**。各块新加的动效做的时候各自照 `docs/MOTION.md` 自查过；全应用的评审（桌面端、网页版、插件）第 5 阶段正在做，手机端的排在翻译回来以后。真窗口里那几项和 `/review-animations` 要用户在场。

### 1.0 发版的顺序

**对外的每一步做之前都要问用户，这一次的批准不带到下一次。** 「维护者」指要用他的账号、证书、密钥才做得了的。

| # | 做什么 | 谁 |
|---|---|---|
| 1 | 下面「还欠的验证」里发版前的几项做完，「要用户定的」定下来 | 协调人、用户 |
| 2 | 改版本号：仓库根 `Cargo.toml` 的 `[workspace.package] version`（各个 crate、命令行和 MCP 报的版本、服务器镜像、两个手机 App 都读它），加上桌面端另外三处 `apps/desktop/src-tauri/tauri.conf.json`、`apps/desktop/package.json`（`package-lock.json` 跟着）、`extension/manifest.json`。`apps/desktop/release-notes/1.0.0.json` 已经写好（8 种语言）；F-Droid 的更新说明已经按 100001 / 100002 备好 | 协调人 |
| 3 | `python3 scripts/i18n.py check --strict`、整套检查；在主目录里跑 `python3 scripts/gen-licenses.py` 看有没有差别 | 协调人 |
| 4 | macOS：`scripts/build-release.sh`（签名、公证、`check-bundle.sh`）。推标签，建草稿 Release，传 dmg 和源码包。**源码包除了 FFmpeg、aria2、yt-dlp，1.0 起还要附 mpv 0.42.0（`licenses/libmpv/SOURCE.md` 里那一份；它静态链进去的各个库的源码地址也在那里），和服务器 `full` 镜像里 PyAV 自带的那份 FFmpeg（含 x264、x265，来源见 `licenses/server-full-python.md`）** | 维护者（证书、推送） |
| 5 | **先发服务器镜像**：手动运行 `.github/workflows/server-image.yml`（填标签、勾 latest），发到 `ghcr.io/sol1560/captae-server`，再到包的设置里改成公开。**一定在第 7 步之前**：服务器查新版读的是桌面端的 `latest.json`，镜像还没发就会提示一个拉不到的新版 | 维护者，对外 |
| 6 | 公开镜像有了以后补验：拉公开镜像、Railway 用镜像部署（镜像里有 `VOLUME /data`，Railway 拒不拒没试过）、在 Railway 控制台里建模板并发布、试 Cloudflare 的 Deploy 按钮。然后把 README 里的占位（`README-4` 到 `README-6`）补上 | 协调人；建模板是对外 |
| 7 | 手动运行 `release-winlinux.yml`（填标签、勾上传）→ `scripts/release-sign-updates.sh <标签>`（先 `--no-upload` 演练）→ 点「发布」。这一刻装着 0.3.0 以后版本的用户收到更新。Release 说明里写最低系统改成 macOS 12.3 | 维护者，对外 |
| 8 | 发布以后 Devin 三台从 0.5.0 真的走一次应用内更新到 1.0 | 协调人 |
| 9 | 手机端，见下面 | 维护者，对外 |

手机端发布那一天（全文在维护者本机 `work/1.0/p4/d/RESULT.md` 第 8 节，对外的文字草稿在 `work/1.0/p4/d/store/` 和 `fdroid/`；要紧的抄在这里）：

- **先做**：真机检查前三组（下一小节）；定下首页的试用链接、隐私政策网址、上不上法国区、F-Droid 走哪条路。
- **iOS**（都要维护者的 Apple 账号）：① 开发者后台确认三个标识 `app.captae.mobile`、`.share`、`.live` 都开了 App Groups（组是 `group.app.captae.mobile`），有一张 Apple Distribution 证书；② 让 Xcode 生成描述文件（三个目标勾自动管理签名），或者归档时带 `-allowProvisioningUpdates`；
  ③ App Store Connect 里建 App 记录；④ `scripts/mobile/build-rust-ios.sh`，再 `xcodebuild archive`；⑤ 归档以后 `python3 apps/ios/scripts/check-privacy.py <归档里的 Captae.app>` 要说「都对得上」；⑥ 上传，上传时照当时的上架地区回答出口合规
  （Captae 自己带 TLS 和 SPAKE2，上法国区要交加密申报，所以 `Info.plist` 里故意没写死那一项）；⑦ TestFlight 内部测试，用这个构建把真机检查再过一遍；⑧ 外部测试、填商店信息和隐私问卷（答「不收集数据」）、交审核；⑨ 过审以后手动发布。
  同一个版本再传一次时构建号加一：`CAPTAE_BUILD_NUMBER=2 scripts/mobile/version.sh ios`。
- **Android 的发布密钥只由维护者建、自己保管**（`keytool -genkeypair … -storetype PKCS12 -keyalg RSA -keysize 4096 -validity 10000`），放仓库外面，写 `~/.config/captae/android-signing.properties` 或者给四个 `CAPTAE_ANDROID_*` 环境变量（DESIGN 18.10）。
  **丢了或者忘了密码，就再也发不了能覆盖安装的更新。** 不进仓库、不进 CI，至少两处离线备份；建好记下证书的 SHA-256 指纹，写进 README 和 Release 说明。
- **Android 出包**：`scripts/mobile/build-rust-android.sh`、`scripts/mobile/android-engine/build.sh`，`cd apps/android && ./gradlew :app:assembleRelease`（出 arm64-v8a、x86_64 两个包）；`apksigner verify --print-certs` 对指纹、`aapt2 dump badging` 看 `versionCode` 是 100001 / 100002；
  **装到真机上把主路走一遍（release 开着 R8，裁坏了只在运行时才崩），没过不要发**；算 SHA-256，传到 Release。
- **F-Droid**：自己的仓库（另一把签索引的密钥，`fdroid update`，传到一处静态文件服务）还是改到能进官方仓库（估 1 到 2 周，放到 1.0 之后），等用户定。IzzyOnDroid 明文不收用生成式 AI 写的应用，不该瞒着去交。
- 发布以后把 README 里的占位 `README-2`、`README-3` 补上。

### 发版前还欠的验证，和要人用手做的检查

| 什么 | 要什么 | 步骤、脚本在哪（维护者本机 `work/1.0/` 下） |
|---|---|---|
| **用户在场的一次，约一小时** | 屏幕开着、用户在 | |
| 真窗口里看动效：玻璃底下有东西在动、120Hz 下的模糊互换、提示条浮在设置上、真文件缩略图淡入；1.0 新加的播放器、时间轴、搜索结果 | | 第 5 阶段动效那一块出步骤（`p5/d/hands-on/`）；评审记录要用户自己执行 `/review-animations` |
| 剪辑页按一次真的 ⌘Z / ⇧⌘Z（macOS 的菜单会先拿走带 ⌘ 的键，已改成菜单转给页面，验证时用的不是真键盘） | | `p2/f/RESULT.md` |
| 进出全屏系统过渡的那一秒；出全屏有 2–4 帧画面大小不对；拖窗口边时画面边上的缝 | | 同上，用眼睛看 |
| 浏览器插件：点工具栏图标弹面板；把「网站访问权限」收紧以后申请权限；「这台电脑 / 我的服务器」来回切、服务器停掉时退回本机 | 真的 Chrome | `p3/d/RESULT.md` 第 9 节 |
| 全仓库安全扫描开始前的确认 | | 不许替用户默认 |
| **候选版上，协调人做** | | |
| 全仓库安全扫描（high 档）、修、再扫改动；摘要写进 `SECURITY.md`（留了占位）和 Release 说明 | 用户先确认 | |
| 真素材库的副本上 30 条查询（中英各半，带夜景和暗场）：定英文的下限（现在 0.165，量化以后漏一条）、看 Mac 上 int8 在暗画面上够不够好（不够就 Mac 也换 fp16） | 用户的素材库副本 | `p2/c/RESULT.md`、`p2/merge/int8check/` |
| 4K HEVC 10bit 60fps 连播 60 秒，在别的活都不跑的时候连做 5 遍（之前 8 遍里 2 遍成阵掉帧，原因没确定） | 安静的机器 | `p2/a/real/run-visual.sh perf` |
| macOS 12.3 – 13.x 的老系统上起一次、搜一次画面（最低系统是推出来的，没有老系统可试） | 一台老系统的 Mac | `p2/d/RESULT.md` 第 4 节 |
| 合并以后的代码在真的 Cloudflare 账号上再走一遍（那三轮是在合并之前的分支上做的） | 先问用户；部署前先起到点自己删的保险 | `p3/b/cf-plan.md`、`p3/b/scripts/` |
| amd64 的 `full` 镜像里搜画面（只在 arm64 上验过） | Docker | `p3/c/scripts/` 的 `misc.mjs F` |
| `i18n.py check --strict`；手机端另外 6 种语言翻齐（没翻齐时这些语言的用户看到的是中文不是英文，不能这样发） | 翻译那几块回来 | |
| Railway 上两个测试项目 2026-12-06 以后列一次，确认彻底删掉了 | | `p3/c/logs/` |
| **Devin 三台真机** | 候选包 | |
| Windows、Linux 的打包（Windows 的打包脚本带 ONNX Runtime 那一段还没在任何地方执行过；Linux 打包镜像里的 tauri-cli 要先升到 2.12 以上）；搜画面（fp16、模型自检、Windows 缺 VC++ 运行库时的提示）；`<video>` 壳的预览和剪辑；从 0.5.0 应用内更新到 1.0（用本机的测试更新地址） | | `p2/a/RESULT.md` 第 6 节、`p2/b` 第 7 节、`p2/c` 第 7 节、`p2/d` 第 6 节、`p2/e` 第 9 节、`p2/f` 第 9 节 |
| **真机和要用手拖的模拟器**（全文 `p4/d/HANDS-ON.md`，6 组；前三组发 TestFlight、发 APK 之前做） | | |
| 一台 iPhone（40 分钟）：后台下载、Live Activity、相机扫码配对、本地网络权限、边下边播、换封装再放、分享菜单、旁白、大字号 | 真 iPhone | 第 1 组 |
| 一台 iPad 加 Apple Pencil（20 分钟）：划一道、圈住、Pencil Pro 的三样、分屏拖链接。**这一组全部没验过**，过了商店描述里才能留 Pencil 那几句 | 真 iPad 和笔 | 第 2 组 |
| 一台 Android 手机（50 分钟）：相机扫码、各种封装拖进度条（看有没有触发换软解）、TalkBack、**用发布密钥签的 release 包把主路走一遍** | 真 Android 手机 | 第 3 组 |
| 一台真域名、公开证书的服务器加两台手机（30 分钟）：扫码、蜂窝网络、自己造的根证书（Android 应连不上、iPhone 装了并信任以后连得上）、撤销 | **要花钱，先问用户** | 第 4 组 |
| iPhone Duo 模拟器用手拖：分屏左右两半、分屏里的滑回、从 Safari 拖链接（自动化进不了分屏） | 人手 | 第 5 组 |
| iPad 模拟器 27.2 和 26.5 各看一遍 | | 第 6 组 |
| **发布公开镜像以后才能做的** | | 见「1.0 发版的顺序」第 6 步；另外 `ci.yml` 新加的几个任务和 `server-image.yml` 都还没在 GitHub 上跑过，第一次推送、第一次发镜像时要盯着 |
| **还是要维护者自己做的**（0.4.0 起就欠着）：真账号在浏览器里登录一次再下要登录的视频 | 真账号 | |

### 要用户定的（攒着的）

- 要不要先发 0.5.1：1.0 把 macOS 最低系统提到 12.3，12.0–12.2 上装着 0.5.0 的人收到应用内更新以后会打不开（0.5.0 装更新前不看系统版本）；抖音图集读不到的修正和那 10 条安全修复也可以一起挑过去。建议发。
- 画中画做不做（建议 1.0 不做）；Android 要不要剪辑页（建议 1.0 不做）。
- 手机端：F-Droid 走哪条路；上不上法国区；隐私政策网址（App Store 必填，现在没有这一页）、支持网址、版权栏写谁；审核员怎么看配对以后的功能（建议先录一段真机视频）；商店文字、审核备注、F-Droid 描述（已经在仓库 `apps/android/app/fastlane/` 里）过目；
  上架版的程序文件里搜得到「yt-dlp」两百多处（共用的核心库里调用它的那一层，走不到），要不要加编译开关拿掉（建议不加，审核备注里照实说明）；Android 正式版不认用户自己装的根证书、只有局域网 http 地址的服务器配不了手机，这两样现在是有意的。
- 三个端首页的「Sintel 预告片」试用直链（`download.blender.org`）对机房的出口地址回人机验证（403）：部署在机房的网页版点它多半失败，iOS 的审核备注草稿也叫审核员点它。换成哪里的文件要对外放东西，没动。
- 搜画面模型的正式下载地址（现在是 Hugging Face 上别人转换的那一份）。
- 服务器镜像发到 `ghcr.io/sol1560/captae-server` 并改成公开；在 Railway 控制台里建模板。再上 Cloudflare 真账号验证时怎么登录（上次是把命令行的登录令牌经环境变量交给 `wrangler`，没有新建令牌）。
- 许可证的新说法（`docs/LICENSING.md`、`CONTRIBUTING.md` 和本文最后一节那几句）：草稿在 `work/1.0/p5/c/licensing/`，用户看过再合。README 是对外的文字，推送前过目。
- 清理：本机 Docker 里各块留下的镜像和卷、钥匙串里 `registry.cloudflare.com` 的登录项、`work/1.0/` 下几十 GB 的验证数据。

### 已知的毛病和限制

- **播放器（macOS）**：4K HEVC 10bit 60fps 连播偶尔成阵掉帧（8 遍里 2 遍，原因没确定）；拖窗口边时画面边上有 2–5 点的缝（右栏小预览 5–7 点），停手就对齐；出全屏有 2–4 帧画面大小不对；关键帧很稀的 TS 精确跳转以后逐帧不准（Homebrew 的 libmpv 也一样）；
  菜单里的「撤销」「重做」换成自己的项以后不会变灰；窗口不在最前面时鼠标移上去控制条不出来。以后给页面加 ⌘ 开头的快捷键要先看和菜单项撞不撞（DESIGN 9.4）。没验证到：HDR、外接屏和多块屏幕、长时间播放的内存、一小时的长片、AV1 软解。
- **Windows、Linux 的预览**还是 `<video>`，只在 Mac 的 WebKit 里强行打开冒烟过，真机上没看。
- **剪辑**：无损把几段拼成一条时每个接缝多出 0.1 秒左右（画面定住两三帧），是照搬包的性质，导出栏里写明了；留白默认 0.3 秒没有拿真素材调过；手机和桌面同时改同一条的方案，后写的算数。
- **搜画面**：中文查询显示的结果大约一半是对的（英文基本不凑数），界面上标着「不一定都对」；命中率是在一个小测试集上量的（498 帧，标注没人复核）；Mac 上 int8 在压暗的画面上偏得多一些，Linux arm64 上 fp16 有的图会偏（只有服务器的 `full` 镜像用到）；
  每帧起一次 ffmpeg，建索引时大头的时间在它；手机连着的时候电脑才下好模型，要重连才出现「画面」那一组；AppImage 版拷到数据目录的那份命令行旁边没有 ONNX Runtime，桌面端没开时它搜不了画面；macOS 编译时要从 `cdn.pyke.io` 下 `ort` 预编译的静态库（有校验和）。
- **抖音**：deno 签名那条路靠的是抖音今天的校验方式；只在印尼这一个出口上读过，机房和大陆出口没测；访客 cookie 和签名能用多久、一天读很多次会不会被限没测；桌面端「隐藏网页没拿到就退到直接请求」这条退路没在真的抖音上触发过；deno 签名在 Windows 上没执行过。
- **内网地址检查拦不住的**：yt-dlp、ffmpeg 自己跟的跳转（靠部署兜，`docs/DEPLOY.md` 2.4）；走 http 代理、`socks5h` 时域名在代理那头解析，只拦得到写明的内网地址。插件的后台再读列表时「同一个网站」从严以后，页面和列表不在同一个域名的网站在面板里读不到清晰度（下载不受影响），没拿真网站量过影响面。
- **服务器**：没有登录记录、没有列出所有登录着的设备的地方；256 MB 内存下有子进程被系统杀过一次（文档写留 512 MB 以上）；连着的插件能取消「任何一个插件加的任务」，不分是哪个浏览器加的；改之前恢复过的旧任务会被当成网页给的地址拦下，重新加一次就好；
  Railway 上重新部署的几秒里页面是 502，界面没有专门的提示。Cloudflare 上：不打招呼的硬停最多丢最后一秒写进库的东西；下到一半被停的任务从头下；`full` 镜像没试过；字幕和文字稿的导出文件不传 R2。对象存储：直接用访问密钥连 R2、B2、AWS S3 没试过；从对象存储改回本地卷没做。
  没验证到：真的 NAS、真的 arm64 和 x86 机器、真的认证器（用的是浏览器的虚拟认证器）、Safari、Firefox、手机浏览器；Cloudflare Tunnel、Tailscale、Caddy 对真域名只核对了配置的写法。
- **手机端**：真机一次没测过；大字号下几处被截（Android 的面板标题、下载条、分段控件；iOS 输入卡的两颗、剪辑页的导出条）；iOS 设置里「已配对的电脑和服务器」那一行旁白把名字读两遍；Live Activity 只在 App 活着时更新；
  Android 模拟器的硬解从「不是 IDR 的 I 帧」起解会卡死，加了 5 秒不出帧就换软解的兜底，真机上会不会触发不知道；服务器的地址换了要重新扫码；相册里没加白边的配对二维码有一次没认出来，原因没查；iPad 只有 26.5 的模拟器截过图。
- **别的**：桌面端预设步骤写「移动到「参考」文件夹」时建出来的文件夹名多一个引号（改了会换掉老用户已有的文件夹名，留着）；Ubuntu 22.04 上 `engine::remux` 的两条测试照旧不过（apt 的 ffmpeg 4.4，CI 里跳过）；
  这台开发机的系统代理不肯转发到本机地址时，测试里连本机假服务的地方会成片地挂，所以加了 `.cargo/config.toml` 给 `cargo` 起的进程设 `NO_PROXY`。

### 工具和脚本放在哪

- `cargo deny` 没装进 PATH，在维护者本机 `work/1.0/p1/c/tools/cargo/bin/cargo-deny`（0.21.0），配置是仓库根的 `deny.toml`。
- `python3 scripts/gen-licenses.py` **只在主目录（装了 Android 依赖的那个工作区）里跑才准**，别的工作区里 `licenses/android-libraries.md` 会少一行（`rustls-platform-verifier`）。
- 藏着窗口的开发版真后端：外壳、换标识的配置、往页面里送 JS 的脚本在 `work/1.0/p1/merge/real/`、`p2/merge/real/`；两套界面检查（下载页 34 项、素材库 47 项）在 `p1/merge/ui-check/`。
- 播放器要看画面的测试 `p2/a/real/run-visual.sh`；搜画面各平台各精度的对比 `p2/merge/int8check/`；「换一段声音」那条 ffmpeg 命令空转的复现 `p5/apad/`。
- 服务器：端到端主脚本和容器里的浏览器 `p3/a/scripts/`（`e2e.mjs`、`extras.mjs`）、`p3/b/scripts/`（对象存储、Cloudflare，上真账号的规矩和删除脚本在 `p3/b/cf-plan.md`）、`p3/c/scripts/`（镜像里的补验、Railway）、
  `p3/d/scripts/`（`walk.mjs` 每页点一遍看有没有被拒的命令、插件连接全过程）、`p3/merge/tools/`（Ubuntu 里的测试 `linux-test.sh`、预设搬文件、对象存储下搜画面、恢复任务的语言）。
- 手机端：合并以后重编两边的脚本 `p4/merge/tools/rebuild-mobile.sh`；发布准备的验收和归档核对 `p4/d/tools/`（`final-checks.sh`、`archive-check.sh`）；真机步骤 `p4/d/HANDS-ON.md`。
- 文档里引用的路径、节号、命令核对：`p5/c/tools/check_docs.py`。
- 整套检查放后台跑时：从脚本或 zsh 里用 `( … &)` 起的程序会忽略 SIGINT，录直播的四条测试（`stop_and_save_recording` 这一组）停不下来、超时报失败，不是产品的问题。
  本机的并行脚本 `work/release-1.0/checks/run-par.sh` 开头先把 SIGINT 恢复再跑。
- 没有 Windows、Linux 真机时用 GitHub Actions 测打好的包（公开仓库免费，2026-12-24 的做法）：临时分支只放脚本，从打包那次运行里取安装包，真的鼠标键盘点一遍，测完把分支、运行记录、结果包都删掉。
  脚本留在本机 `work/release-1.0/actions/`。那种机器没有显卡加速，抖音常要验证，声音没有输出设备。
- 上外面的平台测试出过一次事（Railway 的测试项目留了 26 小时，子任务断在删之前）：之后的规矩是部署前先把删除写成脚本、在本机起一个到点自己删的后台保险，写进了 `AGENTS.md`。

## 加入 Apple Music，和 1.0 候选版发版前的审查（2026-12-06 — 12-08，本地分支 `apple-music`，还没发版）

用户 2026-12-06 加的一块功能（「加入 Apple Music」，只有 macOS 桌面端），做完以后用户要的是：确认代码是最新的、全部跑一遍端到端、再看一遍有没有 bug、准备发布但先不发。
计划、各块的说明和结果在维护者本机 `work/apple-music/`（`PLAN.md`、`m1/`–`m4/`、`merge/`）和 `work/1.0/rc/`（`fix/` 下各块的说明和 `RESULT.md`、`logs/`、`am/`），不进仓库。做法写在 `docs/DESIGN.md` 对口的节里，下面只记状态。

### 分支和状态

- **`apple-music` 从 `rc/1.0` 的 76dc281 开出，比它多 44 个提交（算上记这一节的这一个）、不落后（可以快进）。从来没有推送过，也没有发布过任何东西。** 公开仓库的 `main` 还是 8da32cc（0.5.0，2026-12-08 核对过）。
  `rc/1.0`、`public-main` 两个分支这一轮没动。1.0 是从 `apple-music` 发（把 `rc/1.0` 快进过来）还是不带这块功能发，等用户定。
- **版本号还是 0.5.0**（四处都是）。上面「1.0 发版的顺序」照旧有效，这一轮做的是它的第 1 步里协调人能做的那一半。
- 这一轮的做法：协调人自己读代码审一遍、列出问题，核心库和服务器的自己改，Android、iOS、桌面端和网页版的界面、浏览器插件、译文、文档各开一个子任务（说明在 `work/1.0/rc/fix/*.md`，子任务不写 git），
  交回以后协调人核对、提交，最后在最终的头上把整套检查和端到端重跑一遍。

### 「加入 Apple Music」做成了什么（DESIGN 6.4，README「加入 Apple Music」一节）

- 素材库里的歌和 MV 右键「加入 Apple Music…」（详情里也有按钮）：ShazamKit 认歌（认不出按视频标题搜）→ iTunes 查询接口、MusicBrainz 补歌名、专辑、曲序、封面 → AMLL TTML 歌词库、LRCLIB 找歌词（也能用视频自带的字幕、自己贴的）→
  只要音频（.m4a）或者音乐视频（.m4v），只要音频时默认剪掉 MV 前后多出来的片头片尾 → 写标签 → 用 Apple 事件加进「音乐」的「Captae」播放列表；带时间的歌词另存一份 TTML 在素材旁边。
  没被允许控制「音乐」时改放进「自动添加到音乐」文件夹。可选在本机对歌词时间（语音识别；再装「更准的对时间」，下载约 2.1 GB，要 Python 3.10–3.13）。设置里多了「Apple Music」「在本机对歌词时间」两组。
- 计划里的 M1（核心库）、M2（Mac 系统接口）、M3（本机对时间）、M4（桌面端界面）做完并合并；M6 的文档、README、更新说明、8 种语言的译文这一轮补齐了。
- **没做的：M5（浏览器插件网页上的菜单、AI 助手、命令行三个入口，用户 12-06 定的范围里有）和 M7（完整验收）。** 1.0 带不带这三个入口等用户定。
  另外：改不了「音乐」里已经加过的那一首（只能「改了再加」一份）；Windows、Linux、网页版、手机上没有入口（接口报「只有 Mac 版能用」）。
- 实测到的程度：M2 在虚拟机里用真的 ShazamKit、真的「音乐」走通过（`work/apple-music/m2/RESULT.md`）；之后都是藏着窗口的开发版加假的「音乐」宿主（`CAPTAE_TEST_MUSIC_HOST`），不碰这台电脑上真的「音乐」资料库。

### 发版前的审查修了什么（`b02f2fe..fcee9da`，26 个提交，提交说明里每一处都写了现象和改法）

| 提交 | 哪一块 | 要紧的几处 |
|---|---|---|
| 89cf298 | 服务器镜像 | 镜像编不过（核心库 `include_str!` 了 `scripts/captae_align.py`，Dockerfile 没拷）；serde_json 升到 1.0.157（`cargo deny` 的 advisories） |
| d82addf、3567a85 | 服务器、对象存储 | 登录限速对并发不成立（恢复码、访问密码一次只验一个）；对象存储上同名文件互相覆盖；代理密码能被送到别的机器；网页入口能改外部工具的路径；启动时清上传的半成品 |
| 7c6316a、dec7629、61b2f89 | 核心库、下载 | 上行慢时对象存储永远传不上去（读超时）；搜画面把暂时读不到的素材永久记成没看成；标题一样的另一条视频被当成下过的；自带下载器的半截交给 aria2c 一直失败 |
| 5a29877、462e3b2 | 剪辑 | 无损导出的起点会退到前一个关键帧；字幕比片子长时「只留这几句」算出反的时间段 |
| 4a5f525、31009b7 | 加入 Apple Music 核心库 | 最后一步被取消时文件被删而歌已经进了「音乐」；歌词文件没加成也写了；临时故障的结果存一天；iTunes 一个地区出错就放弃 |
| d14093b、b738330、a0957b8 | 手机和电脑之间、内网检查 | iOS 数据容器换位置以后素材全找不到文件（0.5.0 就有）；配对接口撞上时 panic；续传拼出两个版本；sing-box 假地址模式下每个域名都被拦 |
| bc84cb6 | 桌面端播放器 | 第一次建引擎的三处时序（互相等到超时、换了素材还加载原来那条、超时以后还用句柄） |
| 1ecb895 | Android（18 处） | 长按电脑上的素材点删除会删掉手机上同编号的素材；分享进来的链接重放；通知刷得太勤 |
| 826288b | iOS（16 处） | 存到手机同名互相覆盖；扫码页上的出错提醒弹不出来；导出状态串到别的素材；「发到电脑」只开扫码页 |
| 6d7d1c9 | 桌面端和网页版界面（17 处） | 重连后任务一直「进行中」；长命令被代理掐断后页面当成失败、再点一次多一份；没存上就导出旧方案；「加入 Apple Music」弹窗 7 处 |
| ab70d4a、0897635 | 浏览器插件（7 处） | 服务器停在反向代理后面时不退回本机；令牌网页部件读得到（挪进插件自己的 IndexedDB）；交登录状态时标签页换了网站 |
| 6509b5f、dec790e、d0ec758、d9db246 | 文档、译文 | 两份 README、更新说明 1.0.0（8 种语言各 14 条）、DESIGN / DEPLOY / AGENTS、「加入 Apple Music」的 4 种语言界面译文和 6 种语言核心库译文（共 812 条） |
| 3c0e2a3 | 加入 Apple Music 的文字 | 系统权限窗口上的按钮现在是「允许」不是「好」（提示改成不点名按钮）；英文步骤线每步下面多一行重复的小字；英、德、法文下拉项被截 |
| 5fafc5e | 测试 | 无损导出的新测试在 Ubuntu 22.04（ffmpeg 4.4，CI 的 Linux 那一组）上不过，推上去 CI 会红 |
| fcee9da | 打包 | `check-bundle.sh` 把 ONNX Runtime 预编译库里带的 GitHub 构建机路径算成打包人的主目录，正式打包时每次都报失败；正式构建里 3 条 `unused_mut` 警告 |

### 最后一遍核对（2026-12-08）

| 什么 | 在哪个头上 | 结果 |
|---|---|---|
| `cargo test --workspace` | 3c0e2a3 | 710 条过、0 失败、编译 0 警告（核心库 588、接口 10、桌面端 23、手机端 27、遥控库 22、服务器 32 + 1 + 1；被跳过的 8 条都是标了 `ignore` 的计时和生成数据的） |
| 搜画面带真模型（不许跳过）、「加入 Apple Music」联网测试 | 3c0e2a3 | 65 条、70 条，都过 |
| Windows 交叉检查、`cargo deny check`、`gen-licenses.py` | 3c0e2a3 | 都过；许可清单重新生成没有差别 |
| 手机端：Rust 核心重编，iOS Debug / Release、Android `assembleDebug` / `assembleRelease` | 3c0e2a3 | 都编得过（iOS 只有原来那 3 条 AppIntents 提示）；iOS `check-strings.py` 0 条、`test-logic.sh` 33 条；Android 单元测试 35 条、`check-strings.py` 3107 条 0 问题 |
| 前端：`tsc`、正式 / 演示 / 网页版 / 面板四种构建、插件测试 25、`events` 17、`edl` 6、`longcall` 19、`reconcile` 6、`i18n.py check --strict`、`quotes`、插件 js 的 `node --check` 45 个 | 3c0e2a3 | 都过；面板产物重建以后没有变化；8 种语言都齐（界面 2271 句、核心库 1124 句、插件 365 句） |
| Docker 的 Ubuntu 22.04（ffmpeg 4.4.2） | 3c0e2a3 | 接口 10、服务器 32 + 1 + 1、桌面端 19 都过；核心库 584 过、3 条不过：`engine::remux` 那两条老问题，加上新的无损导出测试（5fafc5e 修了，在容器里单独跑过） |
| 容器里的端到端（arm64 `default` 镜像，从 fcee9da 重新建的） | fcee9da | 网页版验收 28 / 28；插件连接 48 / 48；每页点一遍 937 处、被服务器拒掉的命令 0 条。本地卷 67 步过、MinIO 75 步过，各有 2 步没过：一步是「镜像和架构」（脚本拿错镜像名去比，见下面「工具」）；**一步是 YouTube 那条视频没下成，这时候 YouTube 对这台电脑的出口回「要确认一下你不是机器人」**（本机直接用同一个 yt-dlp 读同一条也是这样，05:25、09:56 各试过一次），Captae 照设计报成 `need_verify`；后面靠这条视频的几步跟着没跑（本地卷 7 步、MinIO 11 步：素材库里有、取一段、封面、拖到 70%、ffprobe 看编码、浏览器里能播……）。这几步在 0897635 的镜像上（02:50，YouTube 还没拦）是过的：那一遍本地卷 75 步过、MinIO 87 步过，其余四套的数字和这一遍一样。用完没留容器 |
| 「加入 Apple Music」本机端到端（藏窗口的开发版 + 假的「音乐」，七组 12 个场景，`am/run6.sh`） | fcee9da | 一遍都过：认不出时按标题填、已加过、重新打开以后详情按钮带对勾（没加过的那条是「加入 Apple Music」）、只有声音的在后台继续、第一步时点停止、没允许时进文件夹、加进去那一步出错、Shazam 认出来带逐音节歌词、还没问过权限时的提示（「允许就行」）、等系统窗口（「等你在系统窗口里允许」）、剪掉前后（剪过 291.95 秒、不剪 317.40 秒）。日志里 0 条 panic、没有残留进程、没留半成品。之前两遍（0897635 一遍、fcee9da 一遍）各有 2 个场景没出结果或者读错，查下来都是场景脚本的毛病，产品是对的，脚本改了（见下面「工具」） |
| 桌面端界面逐项检查（演示构建，Playwright） | fcee9da | 下载页 34 / 34、素材库 47 / 47（界面源码从 3c0e2a3 起没变，用的是 03:49 那份演示构建） |
| 译文的版式 | 各自的工作区、3c0e2a3 | 「加入 Apple Music」4 种新语言各拍 57 张；改过文字的几处 7 种语言再拍 98 张，没有被截和折行的 |
| macOS 打包演练（`scripts/build-release.sh`，只做本地签名、不公证、不打更新包；aria2、libmpv 从源码重编，tauri-cli 2.13.0） | fcee9da | 退出码 0、编译 0 警告，打出 205 MB 的 dmg（装好约 503 MB），`check-bundle.sh` 60 项全过，2 条提醒都是只做本地签名时该有的。第一遍（5fafc5e）有 2 项没过，是检查脚本把 ONNX Runtime 预编译库里的 `/Users/runner/…` 当成了打包人的主目录，fcee9da 改了。**版本号没改，打出来的还叫 `Captae_0.5.0_aarch64.dmg`，是 1.0 的代码配 0.5.0 的版本号，不能发给任何人** |

标着 3c0e2a3 的几行没有在 fcee9da 上再整套跑：之后的两个提交动的是一条测试、一句设计文档、打包检查脚本、桌面端三处只在调试版里才改的变量，各自跑过对口的检查（那条测试在本机和 Ubuntu 容器里、桌面端的测试 23 条、调试版检查 0 警告、Windows 交叉检查）；打包演练在 fcee9da 上把整个工作区按正式构建编过一遍。

### 没验证到的

- **真窗口、真机、真账号的一概没有**：上面「发版前还欠的验证，和要人用手做的检查」那张表里的项几乎都还欠着（用户在场的一小时、全仓库安全扫描、Devin 三台真机、真机上的手机 App、真的 Cloudflare 账号……）。这一轮只消掉两项：`i18n.py check --strict` 过了（桌面端、核心库、插件 8 种语言都齐；两个手机 App 的文字表检查也是 0 条有问题），Railway 上两个测试项目列过一次、确认删掉了。
- 桌面端播放器的三处时序（bc84cb6）只过了编译和测试，真窗口里没看。
- 「加入 Apple Music」：真的「音乐」只在 M2 那次虚拟机里走过，审查以后的代码没再碰真的「音乐」；系统权限窗口这一轮没再弹过（按钮叫「允许」是看 M2 的截图和这台 Mac 的系统资源定的，macOS 14 及以前上是不是「好」没有老系统可看）。
- 各块 `RESULT.md` 里「只读代码核对」的条目：iOS 要配对的电脑才走得到的那几条（存到手机重名、旧结果盖新的、待发列表）、相机扫码；Android 要配对的电脑的那几条、release 包没装上跑；
  网页版长命令被代理掐断那一段没有在真服务器加真代理（Nginx 60 秒、Cloudflare 100 秒）上跑过；插件的保险箱没在真的 IndexedDB 上跑过（容器里的插件连接 48 步走到了它）。
- **最终的头上 YouTube 那条下载没验到**（见上表容器端到端那一行）：YouTube 这时候在拦这台电脑的出口，等它放开以后把 `rc3-docker.sh` 的本地卷、MinIO 两套再跑一遍就行（镜像 `captae-p5m-server:arm64` 留着）。
- 译文没有母语者审过；核心库新补的 58 条没在真程序里看过长度。
- **打包只演练了 macOS、只做了本地签名**：Developer ID 签名、公证、应用内更新的包（`sign-update.sh`、`check-update-package.sh`）这一轮没走。Windows、Linux 的打包检查脚本会不会也被 ONNX Runtime 里别人机器的路径绊住没看过（它们带的是动态库，在 Devin 的真机上打包时留意）。

### 已知没改的

- **iOS** 扫码页「输入配对码」没点过具体哪台时取附近的第一台（Android 修了，iOS 要加一步选哪台，没做）；从详情进剪辑页再返回，播放位置回到 0 秒（原来就有）。
- **网页版**：上传前不按扩展名先挡（服务器会拒，要一句新文字）；测试代理、检查订阅、更新引擎、测试 AI 模型这四条不是后台任务，被代理掐断仍会报错（`docs/DEPLOY.md` 写了把代理的超时调长）；预设试运行时连接断着，结果那一行悄悄收起、不说话。
- **插件**：两处文字不够准（交登录状态时标签页换了网站，说的是「这不是一个能交登录状态的网页」；只用服务器的人看到「可以改成下载到这台电脑」）；Chrome 140 以前网页部件还能直接写 `storage.local` 的去向和两个开关（地址和令牌碰不到）。
- **Android**：超出解码器声明能力的片子直接判成放不了（没有能验的设备）；核心的「只提示一次的事」界面上没有地方显示；大字号加长译文时扫码页最下面那颗被挤出屏幕。
- **加入 Apple Music**：重新打开一条正在加的音乐视频时第一步的名字写的是「准备音频」；歌词下拉里语言名很长时「视频的字幕（语言名）」还是会被截；英文核心库里「音乐」不带引号、界面带。
- **用户自己在设置里指定了很老的 ffmpeg（4.x）时**，TS 的无损导出起止不对（那个版本对 TS 的 `-ss`、`-to` 不扣文件开头的 1.4 秒）。随包的是 9.0.2，不受影响（DESIGN 6.2）。
- 德文词表里还有 6 条把「下载」单写成 laden（下载页、上手引导、网页版、插件各一两条，这一轮之前就有），术语表说一律 herunterladen，没有动。

### 要用户定的（这一轮新攒的，上面「要用户定的（攒着的）」那些照旧）

- 1.0 从 `apple-music` 发吗（把 `rc/1.0` 快进过来）。「加入 Apple Music」的 M5（插件、AI 助手、命令行三个入口）是 1.0 之前做，还是 1.0 先带着素材库这一个入口发。
- 什么时候改版本号、打签名公证的候选包（「1.0 发版的顺序」第 2 步起）。
- README 的「加入 Apple Music」一节、更新说明 1.0.0 里新加的那一条是对外的文字，推送前过目。
- 清理（都没删）：工作区 `/Users/sol/Captae-worktrees/rc3-snap`；Docker 里的 `captae-rc-server`、`captae-p5m-server`、两个测试浏览器镜像和十来个 `captae-*` 卷；`work/1.0/rc/`（约 1 GB，其中截图 259 MB、iOS 的编译产物 666 MB）；
  `work/apple-music/m4/e2e/` 下改名留着的测试数据（`home.1207`、`home.1208-*`、`music-fake.1207`、`music-fake.1208-*`，`media/` 里带日期后缀的 `.ttml`）；打包演练打出来的 `target/release/`、`target/sidecar-cache/`。

### 工具和脚本放在哪（维护者本机 `work/1.0/rc/`）

- `rc4-host.sh`：本机这一头一样一样接着跑（全部测试、真模型、联网、Windows、许可、两个手机 App 重编、前端、Linux 容器），日志 `logs/rc4-*.log`。`rc3-docker.sh <前缀> <快照目录>`：从一个快照建镜像，在容器里跑五套。
  **它建的镜像叫 `captae-rc-server`、另打一个标签给各套脚本用，端到端里「镜像和架构」那一步拿后一个名字去比，所以每次都有 1 步不过**，不是产品的问题，脚本没改。
- `linux-one.sh <筛选>`：在 Ubuntu 22.04 的容器里只跑核心库里名字对得上的测试。
- `am/run6.sh`：「加入 Apple Music」的本机端到端，现在用这一份（外壳、驱动和场景脚本在 `work/apple-music/m4/e2e/`；`am/build.sh` 重编那个藏窗口的开发版）。上一遍的测试数据它不删、改名留着。
  窗口一直藏着，页面上有三样和平时不一样，写场景脚本时要绕开，这一轮栽过的都记在这：
  ① 退场动画不走，换了素材、换了步骤以后旧的那一块还留在页面上（挂着 `data-motion-pop-id`）、排在前面，要只读没挂这个的那一块（`b2c-detail.js` 原来取页面上第一颗按钮，读到的是上一条素材的详情）；
  ② 只要音频时声音是直接照搬的，第一步不到半秒就做完，点了「加入」要当场看步骤线，不能先睡一下（`b5-stop.js` 原来点完睡 350 毫秒，「第一步在做」就过去了）；
  ③ 让页面重新载入的那一段（`b2-added`）后面不要紧跟别的场景，紧跟着送进去的脚本会跟着页面一起清掉：另起一次测试版再跑后面的。
  两个改过的场景脚本原样各留了一份（`*.before-1208`）。`am/run.sh`、`rerun.sh`、`run5.sh`、`diag5.sh` 是这一轮前几遍用的，`am/js/` 里是带记录的两段（查上面 ①、② 用的）。
- `pack-rehearsal.sh`：打包演练（只本地签名、不公证、不打更新包）。`tools/cargo/bin/cargo-tauri` 是 2.13.0：**这台电脑全局的 tauri-cli 还是 2.11.5，正式打包前要照「打包」一节升到 2.12 以上**（或者把这个目录放进 PATH）。
- 译文：`fix/i18n/`（`tr/` 是译文的原表，改表、重新生成、重新导入；`shots.py` 拍版式）、`fix/i18n2/`（改那几句文字的脚本和再拍一遍的脚本）。

## 修 issue、推迟手机版、准备发 1.0（2026-12-17 — 12-27，分支 `release-1.0`，已经发布）

用户 2026-12-17：「看一下现在的 issue，给它修一下，之后看看把这个手机版推迟一下，把其他 OK 的功能和这个版本一起端上桌」，中途加了「把 YouTube 的双语字幕嵌进视频里面，用优雅一点的方法，像 Apple 那种」。
计划、每条 issue 的原因、回复草稿、样子的草图和实测都在维护者本机 `work/issues-1217/`（`PLAN.md`、`replies.md`、`subs-design/`、`yt-real/`、`scripts/`、`logs/`），发版的检查和 Devin 的材料在 `work/release-1.0/`。

### 分支和状态

- **`release-1.0` 从 `apple-music` 的 6a57124 开出**（`apple-music` 又是从 `rc/1.0` 开出、能快进），能快进到公开仓库 `main`（8da32cc，0.5.0）之上。12-18 起推成公开仓库的 `rc/1.0`（只为了打包和 Devin 实测，见下面）；12-25 用户同意以后推到了 `main`。`rc/1.0`、`apple-music`、`public-main` 这一轮没动。
- **版本号已经改成 1.0.0**（08d0c67，四处加 Cargo.lock）。更新说明 1.0.0 是 17 条（8 种语言都齐）。
- 用户定的（2026-12-17）：
  - 1.0 不发 iOS / Android App（代码留着、照旧能编）；功能请求只做 #21 多选删除、#17 里「桌面端导入 cookies.txt」，#13 托盘这一版不做。
  - macOS 12.0–12.2：不另发 0.5.1，更新说明和 Release 页写清「更老的 Mac 先别更新」。
  - 发版前验证：本机整套检查 + Devin 三台真机 + 用户在场约一小时；**不做**全仓库安全扫描、**不上** Railway / Cloudflare 实测。（全仓库扫描 12-08 其实已经扫过一次，当时的计划漏看了；12-22 用户定先修完再发，见下面「安全扫描」。）
  - 双语字幕：嵌的方式两种都给、默认字幕轨；烧进画面的样子两种都给、让用的人选。
  - 对外的步骤（推送、发 Release、发镜像、回复和关 issue、PR #22 请签贡献者协议）：本机都准备好以后列清楚，再问一次。

### issue 和 PR

| # | 内容 | 改了什么 | 提交 |
|---|---|---|---|
| 26 | 选 4K 下成 1080p | MP4 的排序先比清晰度（`res,ext:mp4:m4a,vcodec:h264,acodec:m4a`），4K 取 MP4 里的 AV1 | f6b27f7 |
| 18 | 合并慢、CPU 跑满 | 装不进 MP4 时先照搬画面、只转声音（`ffmpeg::into_mp4`），照搬不了才整片重编 | 15721db |
| 11 | 小红书验证过还要验证 | 读笔记带验证窗口的 User-Agent；没有 xsec_token 的报「链接不完整」；验证完重试又要验证时改报 Blocked、不再出「去验证」 | 15721db |
| 24 | OpenAI 预设 gpt-5-mini 停用 | 预设换 gpt-6.1-terra，读设置时把旧名字换掉；400 说 temperature 时去掉再问 | 8fc4b53 |
| 23 | 老 Python 报 `--progress-bar` | 只认 Python 3.9 以上，太老时说清楚；pip < 10 不带这个参数 | 4c0dad6 |
| 19 | N 卡缺 cuBLAS | 识别脚本 auto 时显卡那一步报 CUDA 类错、一句没出时换 CPU 再识别 | 4c0dad6 |
| 12 | 依赖漏洞通告 | quinn-proto、quinn-udp、rustix、p521 / ecdsa 升到修好的版本，撤回的 serde 换掉；其余的 deny.toml 写了原因 | 034bf05 |
| 27 | 开插件后 B 站页头消失 | 等 B 站主程序接管（`data-server-rendered` 去掉）以后才放下载按钮；外壳不借 B 站的类名 | 8aac80a |
| 25 | 「发给 AI」挡住「稍后观看」 | B 站卡片上的悬停预览不出浮动按钮组（`bili.js` 的 `noOverlay`） | 010bf1f |
| 20 | 央视频 720p 花屏 | 央视网私有加密的高清（`/asp/h5e|enc|enc2/`）插件不列、菜单说明；Captae 直接读到也报清楚（`hls::scrambled`，两边同一组例子）。解开不做 | 0b7d5a3、52d934c |
| 21 | 多选删除 | 多选工具条「移到废纸篓」、一次撤销整批；桌面端新命令 `library_trash_many` | 5aaacab |
| 17 | 推荐 youwee | 只做了「桌面端导入 cookies.txt」（只导入 Captae 认得的网站，坏行整份不收、说第几行） | e468568 |
| 16 | 支不支持 Telegram | 不用改：公开频道的 `t.me/频道/编号` 附带的 yt-dlp 能下（实测一条） | — |
| 13 | 关窗口进托盘 | 用户定这一版不做 | — |
| PR #10 | X 图片帖识别、重载清理 | 照它的思路改进来（作者签过贡献者协议，提交里带 Co-authored-by） | 8fb7162 |
| PR #2 | 英文 README 少 except | 照改 | 6d14dbb |
| PR #30、#31 | 英文 README 两处用词（shows up next to、逗号改分号） | 照改 | a1b5af4 |
| PR #22 | 订阅、macOS 浏览器登录提示 | 作者没签贡献者协议，这一版不合 | — |

### 双语字幕放进视频（新功能，DESIGN 6 节「双语字幕」）

- 译文从哪来：网站上界面语言的人工字幕 → 网站自动生成的 → YouTube 自动翻译 → AI 模型；网站上下的那条按时间对到原文上（`align_to`）。
- 放进视频：字幕轨（MP4 / MOV mov_text、MKV 带样子的 ASS、WebM WebVTT，不重新编码）或烧进画面；样子「半透明底」（libass BorderStyle 4）「柔光」。
- 实测：TED 演讲英文、中文人工字幕 315 / 315 句对上，从网址到放进字幕轨整条跑通，AVFoundation 读出 Chinese、English 两个字幕选项；随包 ffmpeg 真烧三种画面两种样子。
  **YouTube 自动翻译 12-17 这台电脑上一连几次 429，一次没下成**：这一路只有单元测试；下不成时有 AI 模型就自动换。

### 推迟手机版

- 界面 `apps/desktop/src/lib/phones.ts`、桌面端 `remote_cmds.rs` 各一个 `PHONES_ENABLED = false`：设置里的「手机」、网页版清单「给手机配对」、首次设置那一行都藏了，桌面端启动不开局域网手机服务（0.5.0 打开过的也不开）。手机 App 发布时两个一起改成 true。
- README、DEPLOY、更新说明里讲手机的地方改成「还在做、之后单独发布」。上面「1.0」一节里手机端发布的步骤、真机检查照旧有效，挪到手机 App 单独发布那一次。
- 官网落地页 `src/site/copy.ts` 里「电脑和手机都能用」没改（那份文案「原样放进来，不改字」；官网不跟这次发），重新部署官网前要改。2026-12-30 改了，见 `docs/SITE.md`。

### 检查（2026-12-17，头 6e30f30；之后的 6c23136 只改了许可清单）

脚本 `work/release-1.0/checks/run-all.sh`（照 `work/1.0/rc/rc4-host.sh`），日志 `work/release-1.0/logs/r10-*.log`。

| 什么 | 结果 |
|---|---|
| `cargo test --workspace` | 723 过、0 失败（8 条标了 ignore） |
| 搜画面带真模型（不许跳过）、「加入 Apple Music」联网测试 | 65 条、70 条，都过 |
| Windows 交叉检查、`cargo deny check`、`gen-licenses.py` | 都过；许可清单只差这一轮升级的依赖版本号，提交在 6c23136 |
| 两个手机 App：Rust 核心重编、iOS Debug / Release、Android | 都编得过（iOS 照旧 3 条 AppIntents 提示）；iOS 文字表 0 条问题、`test-logic.sh` 过；Android 单元测试过 |
| 前端：`tsc`、正式 / 演示 / 网页版 / 面板构建、插件测试 29、`events` 17、`edl` 6、`longcall` 19、`reconcile` 6、`check --strict`、`quotes`、插件 js `node --check` 45 个 | 都过；面板产物重建以后没变 |
| Docker 的 Ubuntu 22.04 | 接口 10、服务器 32 + 1 + 1、桌面端 19 都过；核心库 598 过、2 条不过，还是 `engine::remux` 那两条老问题（apt 的 ffmpeg 4.4） |
| macOS 正式候选包（`scripts/build-release.sh`，tauri-cli 2.13.0，Developer ID 签名、公证） | app、dmg 公证都过（0 条提醒），`check-bundle.sh` 全过，更新包检查全过。`Captae_1.0.0_aarch64.dmg` SHA256 `36f51da6…8f13`，日志 `logs/build-mac-1.log` |

### 推到 GitHub、Devin（2026-12-18，用户当面确认过）

- `release-1.0` 推成公开仓库的 **`rc/1.0`**（6c23136）。`main` 没动、没打标签、没发 Release。
- `release-winlinux.yml` 在 `rc/1.0` 上只打包不上传：run 50263971195。
- `ci.yml` 只在推 `main` 和 PR 时跑，`rc/1.0` 上没跑。正式发版推 `main` 时第一次跑 1.0 的 CI，要盯着。
- Devin：上次用的模型 `devin-swe-2-flash-max` 已经下架，改用 `devin-swe21-max`。
  - macOS 两个会话：r1 https://app.devin.ai/sessions/de5429cd9f624943b2f367410915e090 ，r2 https://app.devin.ai/sessions/15f5550788a34c3d8831fe95cde49c6e 。
  - 模型下架那次另外留下了 3 个没发任务的空会话。
- Windows、Linux 的包是 run 50263971195 打的。两边打包检查都过：Linux 0 条提醒，Windows 2 条提醒（照旧是没签名）。
  - Windows 带 ONNX Runtime 的那一段第一次跑通了，`lib\onnxruntime.dll` 21.6 MB。
  - 下载回来的包和 CI 日志里的 SHA256 一致：
    - exe `f2785d1d…d379b3`
    - deb `91a39d1e…f93289`
    - AppImage `0ab42900…ed8263c`
  - 四个包和 SHA256SUMS.txt 在 `work/release-1.0/rc/`。
- Windows、Linux 各两个会话（2026-12-18 17:56 开）：
  - windows-r1 https://app.devin.ai/sessions/75aeaab84e524ffc98d2e0d0ae905d14
  - windows-r2 https://app.devin.ai/sessions/88d4327017b1408891802e2a7cda207d
  - linux-r1 https://app.devin.ai/sessions/701b66fd78e946ffb7a79daf9681a189
  - linux-r2 https://app.devin.ai/sessions/30254e0fcf6040e4a1aa7bcf1cb07a31
- 说明、附件清单、日志都在 `work/release-1.0/devin/`：`*.final.md` 是发出去的说明，`uploads.jsonl` 是附件清单，`*.jsonl`、`*.out` 是日志。

### Devin 查出来的（2026-12-18 19:30 前交回的部分）

本机等 Mac 两台的启动器 19:1x 到了两小时上限被停（Devin 那边的会话不受影响）。照 0.5.0 的规矩不再开新的两小时等待，改用 `devin/peek.py` 手动查（状态、把各台的消息存成 `<名字>.messages.json`）。

| 哪台 · 编号 | 现象 | 怎么回事 | 处理 |
|---|---|---|---|
| macOS r1 U5、V2，r2 SB1 | 点播放写「这台电脑上放不了」，日志「原生画面层没接上（错误码 -11002）」 | -11002 = -1000 - kCGLBadPixelFormat：画面层只要硬件加速的 OpenGL，虚拟机里没有 | a8b3369：退到系统的软件渲染器。本机小程序和藏窗口的调试版（`CAPTAE_TEST_PLAYER_SOFTGL`）验过，虚拟机里要 Devin 再看 |
| Windows r1 V1 | 没装 VC++ 运行库，模型下好以后设置里「搜索」整组消失，搜画面什么都不说 | 「有没有运行库」看的是「加载成功没有」 | d69c932：只看库文件在不在；加载不了时写原因，缺 VC++ 就说去装、装好重开 |
| macOS r2 T1 | 多选删除点「撤销」没放回来，文件进了废纸篓 | 真删靠独立的 6 秒计时器；鼠标停在提示条上时它不消失，过了 6 秒「撤销」还点得到。单条删除从 0.x 起就这样 | 5f4e2e8：真删跟着提示条走。演示构建三种情形都验过 |
| macOS r2 T2 | 在 Captae 外面删掉文件的那条，确认框里没有「其中 1 项的文件已经不在了」 | 网格里的数据还没刷新 | 5f4e2e8：打开确认框前按编号重读 |
| macOS r2 SB1、SB3 | 「译文从哪来」没出来 | 不是毛病：只有网站字幕一个来源时本来就不出这一行（SB4 配了 AI 以后出来了），说明写错了；翻译结果都对 | 不改 |
| macOS r1 U2 | 标题成了「Rabbit test (1)」 | 那一步跑的是 0.5.0 | 不改 |
| macOS r1 U3 | 手工加隔离标记的 dmg 报「已损坏」 | Devin 加标记的写法造成的，0.5.0 的 dmg 一样报；签名、公证、Gatekeeper 都过 | 不改 |
| Linux r1 U8 | 升级后插件没自己跟到 1.0，面板一度说「没装 Captae」，点扩展卡片的重新加载才好 | 0.5.0 时 Linux 就这样（一台要手动刷新、一台等 6 分钟才跟上） | 记作已知 |
| Linux r1 V4 | 强制 int8 让自检不过以后，换回 fp16 要重新下 785 MB | 强制精度是测试用的环境变量，记录被 int8 盖掉了；用户走不到 | 记作已知 |
| Linux r1 S1 | 做不了 | 机器上已经装了 python3-venv | — |

第二批（19:56 查的；Windows、Linux 四台的启动器这时也到了两小时上限被停，同样不再重开）：

| 哪台 · 编号 | 现象 | 怎么回事 | 处理 |
|---|---|---|---|
| macOS r1 PL1–PL4 | 播放器一节全放不了 | 同上 -11002 | a8b3369 |
| Windows r2 PV2 | HEVC 画面黑、时间照走，不说放不了 | WebView2 没装 HEVC 扩展时解得了声音、解不了画面，不报错，`videoWidth` 0，原来当成只有声音 | 5b7de65：有画面的视频读不出画面算放不了。Chrome for Testing 上复现了浏览器的表现 |
| Windows r1 K2 | 用仓库的检查脚本查装好的程序，报 `mock.py` | 在 `data\venv`（语音识别 pip 装的），Windows 的数据目录在安装目录底下 | 5b7de65：那一项跳过 `data\` |
| Windows r2 PV3 | 窄窗口悬停音量只出提示、不出滑块 | 滑块只在 `(hover: hover) and (pointer: fine)` 时跟着悬停出来，虚拟机的指针多半不算 | 不改，记作虚拟机的环境 |
| Windows r2 PV3 | 全屏静止时指针藏了、控制条不藏；Esc 受焦点影响 | 两样都由同一个 `data-idle` 管，点过全屏按钮以后键盘焦点一直在它上面，控制条就不收；按钮的悬停提示开着时，第一下 Esc 被提示拿去关自己 | f273996：不看焦点；只有提示开着时放大页先处理 Esc。演示构建里 11 项验过 |
| Windows r2 SB1、SB3 | 「译文从哪来」没出来 | 同 macOS，说明写错了 | 不改 |
| macOS r2 CK1 | 悬停「导入 cookies.txt…」没出说明 | Linux 上出了；窗口不在最前时 WebKit 不更新悬停（HANDOFF 记过） | 不改 |
| macOS r2 CK2 | 退出以后 X、Instagram 两行还在，写「未登录」 | 设计如此：常用网站没登录也列出来，方便直接登录 | 不改 |
| Windows r1 V5 | 同 Linux V4 | 测试用的环境变量 | 记作已知 |
| Linux r1 V2 | 搜画面 `snowy mountains`、`a girl holding a sword` 没结果（中文「雪山」有） | 准确度、下限的事（HANDOFF 里欠着「真素材库副本上 30 条查询」定英文下限） | 记作已知。12-22 用户定不挡 1.0，下一版再调 |

Linux r1 做完了：U8、V2、V4 没过，S1 做不了，其余必测都过（K2 打包检查过）。

第三批（12-19 查的，六台都交回了）：Linux r2 的 H.264 停在第一帧是缺 `gstreamer1.0-plugins-bad` 里的 videoparsersbad（f08412d 先做到「8 秒不走算放不了」，f273996 让 deb 依赖它、AppImage 带上这一个插件）；
拖到 6:00 附近黑屏是跳转一个接一个叠着发（f273996 改成一次只发一个）；插件重新加载后旧按钮、图片卡片多一行「null」（e5a55b8）。

备补测材料时自己碰到的一处（12-22）：刚装好、素材库还不存在时，两个进程（桌面端、插件宿主、命令行）同时第一次打开它，有一个会当场报「database is locked」。
切到 WAL 那一句要独占库，SQLite 这时不按 `busy_timeout` 等；`Library::set_up` 改成自己等着重试，最多 5 秒（`library.rs`，测试 `many_open_a_new_library_at_once`）。0.5.0 就有，已经建好的库不受影响。

这些修复都不在 6c23136 的候选包里：最终代码重打候选包，再让 Devin 补测改过的那几项。

### 补测改用 GitHub Actions 和这台 Mac（2026-12-22 — 12-24，用户当面确认过）

- Devin 的额度用完了（`out_of_quota`），Windows、Linux 的补测改在 GitHub Actions 上跑：公开仓库的临时分支 `test/rc-1.0`（空白历史，只有测试脚本，测完删），Windows Server 2022 和 Ubuntu 22.04，装候选包、用真的鼠标键盘操作窗口、截图。
  Mac 的那几项在维护者的 Mac 上用换了标识的测试版做。脚本、结果、截图在维护者本机 `work/release-1.0/actions/`、`work/release-1.0/mac-r4/`。
- 查出、修了的：X 的新版网页接管整份网页时把插件的外壳 `<captae-ui>` 删掉，帖子里的下载按钮点了没反应（41496af，DESIGN 插件那一节的「网页部件」）。
  两条下载在同一毫秒做封面会共用一个文件，一条显示成另一条的画面（816f645）：给文件、临时文件夹起名一律用 `util::stamp()`，不要直接拿 `now_ms()`。
  同一个视频换一档清晰度再下，拿到的还是以前那个文件；两档同时下，有一个会失败（DESIGN 4.1「以前下过的直接用」）。
  Linux 上有的 MP4 一放就停在 0.17 秒，停着拖完进度画面有时是黑的（5d58e0c）：都是 WebKitGTK 自己的毛病，绕法在 DESIGN 9.4。
- **最后一轮（5d58e0c 打的包，2026-12-24）**：Windows 播放器 37 条、下载 14 条、搜画面 7 条、插件 10 条都没有不过的（各有 1 条做不了：抖音一条被要求验证；VC++ 那条是机器的环境）；
  Linux 播放器 37 条、AppImage 8 条都过，下载 19 条里只有抖音 3 条被要求验证；停着拖进度 46 次没黑过，会停住的那个 MP4 放 12 次都在走。
  没有显卡加速，真显卡上的 Linux、Windows 11 没测过。临时分支、它的 14 次运行和结果包都删了。
- 看着像毛病、其实不是的：Windows、Linux 右栏的小预览是系统的播放器（`Detail.tsx` 的 `LegacyPreview`），放大以后才是 Captae 自己的；「保存成」菜单里的「其他格式」停上去就展开、再点一下会收起（组件库原样）；
  抖音在 GitHub 的机器上时好时坏，是它拦机房的网络：Windows 上下成了一条视频、一条图文，Linux 上三条都被拦，同样的三条在维护者的 Mac 上都读得到。

### 安全扫描（扫描 2026-12-08，修复 2026-12-22）

- 报告在维护者本机 `CLAUDE-SECURITY-20261208-073419/`（不进仓库），扫的是 6a57124，力度 medium：27 条，0 严重、0 高危、8 中危、19 低危。
- **23 条修了**，每条的现象、改法、测试写在提交说明里，做法写在 DESIGN 对口的节里：

| 提交 | 哪几条 | 改了什么 |
|---|---|---|
| ddb184d | F1、F3、F7、F14、F24 | 要拦内网时 yt-dlp、ffmpeg 从本机过滤代理（`net/gate.rs`）出网，每条连接都查；跳转包装拆到底再查；网页里写的地址只认 http(s)、前面加 `--`（DESIGN 4.4） |
| 236f87e | F2、F8、F9、F12、F22、F23 | 通行密钥登录不锁、登录票按来源限；数据目录和库的权限；代理密码不会被换到别的主机；调用记录分类留（DESIGN 6、7、17.3） |
| d9eb2a8 | F4、F15、F16、F17、F21、F25、F27 | 成品先进中间目录再挪，同名的用户文件不动；M3U8 边下边写盘；网站给的东西都有上限（DESIGN 4.1） |
| fc6a246 | F5、F6、F11、F18、F26 | 回放时别的网站的内容不给复刻的网页读；存网页的编号由后台发；取图逐跳查；按钮不漏「下载过没有」（DESIGN 第 8 节） |

- **没修的 4 条**（F10、F13、F19、F20）只和手机配对、手机 App 有关。1.0 不开这个服务（`PHONES_ENABLED = false`），随手机 App 发布前修，那时要先看这份报告。
- 还拦不住的写在 DESIGN 4.4 和部署文档第 12 节：`https://`、`socks4` 的用户代理接不上过滤代理；域名由代理那头解析时看不到真地址；复刻的网页让整个标签页跳走。
- 扫描不等于每个文件都读过（报告的「Coverage」列了哪些没读，另有 77 处研究者记下的可疑点没有再跟）。修复以后没有再扫一遍。

### 用户在场的检查

- 清单在 `work/release-1.0/hands-on/README.md`，用的是换了标识的验证版 `hands-on/CaptaeR10.app`（12-24 用最终代码 5d58e0c 重编过）。
  - 有菜单栏，⌘Z 走的是和正式版一样的「编辑」菜单。
  - 数据在 `hands-on/home/`，测试素材在 `hands-on/t/`。
- 本机测试网站（18834）和假 AI 模型（18835）由 `devin/kit/e2e100.py` 起。

### 发布第一段（2026-12-25 — 12-26，用户同意「开始第一段」）

- **`main` 推到公开仓库了，标签 `v1.0.0`（22cb1a9）打了，Release 是草稿、没有点「发布」**。标签之后 `main` 上只多了 README、打包流水线、检查脚本、签名脚本和文档，产品代码和标签一样。
- 第一次在 GitHub 上跑的 1.0 CI：`install_into_temp_home` 没过，因为 GitHub 的 Ubuntu 预装了 Chrome、Edge，测试以为机器上没装浏览器（c406aa4，只改了测试）。改完四组都过。
- **服务器镜像公开了**：`ghcr.io/sol1560/captae-server` 的 `1.0.0`、`latest`、`1.0.0-full`、`full`，都有 amd64 和 arm64，不登录就能拉（`server-image.yml` 51812746023）。
  照 README 的命令从公开镜像起过：arm64 健康、认领页打得开；amd64 在模拟器里健康。`full` 只查了每一层都取得到，没起过。
- Windows / Linux 的包打了三次，**草稿上的是第三次**（51821556024）：
  1. 51812750997：Linux 成了；Windows 的检查脚本误报，安装方式标记后面碰巧跟着大写字母，被一起读进去了（cd24c74 改成按定长认）。
  2. 51816275811：只重打 Windows，成了。和候选包逐个文件比时发现大小不对：Rust 的 stable 在测完候选包以后从 1.100.1 换成了 1.101.0，这两次打的都是没测过的编译器编的。
  3. 流水线把 Rust 钉在 1.100.1（b28953c），两个平台都从标签重打。**换 Rust 版本时先打候选包测过再发。**
     和候选包逐个文件比：只有两个主程序（差几百到几千字节）和每次现编的 aria2c 不同。这一次的包本身没有再装上测，测的是同一版编译器、同样产品代码打的候选包。
- 应用内更新签好、传上去了（`release-sign-updates.sh v1.0.0 --run 51821556024`）。草稿上一共 20 个文件，从 GitHub 取回来核对过：`latest.json` 四个平台、四个签名、`SHA256SUMS.txt`、9 个源码包都对。
- 从标签打、但检查脚本要用新的时候：`gh workflow run release-winlinux.yml --ref main -f tag=<标签> -f upload=true -f only=<all|windows|linux>`，标签不用挪。
- 到 GitHub 的网很慢（单路约 20 KB/s）：大文件用 `work/release-1.0/actions/getasset.sh`（草稿上的文件）、`image-check/fetch.sh`（公开镜像）多路取，都核对 SHA256。

### 发布第二段和覆盖（2026-12-26 — 12-27）

- 用户 12-26：「请你做完直接发布」。2026-12-26T15:41:38Z 点了「发布」。
- **从公开的 0.5.0 真更新到公开的 1.0.0**（GitHub Actions 的干净机器，临时分支 `test/update-1.0`）：Windows 两种（重新打开、退出时装）、macOS 两种、AppImage 两种都过，**deb 没过**：
  1.0.0 的 deb 比 0.5.0 多依赖一个 `gstreamer1.0-plugins-bad`，应用内更新是 `dpkg -i`、不会补装，停在「没配置好」。当晚先把线上的 deb 换成只改了这一行的（改成「推荐」），并验证了装坏的人用 `sudo apt --fix-broken install` 能修好。
- 用户要「打开的时候看到建议加入微信群、QQ 群」，和 deb、#32 一起放进 1.0，**不另发 1.0.1、覆盖 1.0.0**。标签 `v1.0.0` 从 22cb1a9 挪到了 4d17ab8，多出来的产品改动：
  - 入群邀请（DESIGN 15.8）。
  - deb 的依赖改成推荐，检查脚本多查一条「没有 0.5.0 里没有的依赖」（DESIGN 14.7）。
  - #32：小红书登录以后网页要验证时，不带登录状态再读一次（DESIGN 4.10）。没有用真账号测过，只有用假 yt-dlp 的单元测试。
- **换微信群的二维码**：码 7 天过期，现在这个（2026-12-31 换的，「Captae 中文区用户交流-2」群）写着 1 月 8 日前有效。拿到新码以后改 `apps/desktop/community.json` 的 `url`（二维码里的 `https://weixin.qq.com/g/…`）和 `until`，推上公开仓库的 `main` 就行，不用发版，已经装好的 Captae 下次显示时读到新的。
  没换的话，到日子那天微信群自己不显示，只剩 QQ 群。微信群满 200 人以后扫码进不去（微信的规矩，只能拉人），那时把 `wechat` 改成 `null`。
- 覆盖前后测了什么：
  - 本机整套检查、Windows 交叉检查、Ubuntu 22.04 容器、GitHub 上的 CI（51974736412）都过；容器里还是那 2 个 `engine::remux` 老问题。手机端两边只重编、跑单元测试，没起模拟器。
  - macOS 包用 4d17ab8 本机打的（公证 0 条提醒、检查脚本全过），Windows / Linux 是 `release-winlinux.yml` 51974739420，三个安装包和 CI 日志的 SHA256 对上。
  - 换之前：四种安装包在 GitHub 的干净机器上各测了一遍（英文界面不弹邀请、中文弹一次、两个二维码从截图里解码和 `community.json` 一样、设置里还能打开、能下载）；deb 是从 0.5.0 用 `pkexec dpkg -i` 装上的。
  - 换之后：从公开的 0.5.0 应用内更新到公开的 1.0.0，Windows 两种、AppImage 两种、deb、macOS 两种都过，更新后切成中文也弹邀请；Release 上 19 个文件按公开地址下载、校验值都对（51989427840，Mac「退出时装上」补跑 51990053618）。
  - 服务器镜像从新标签重发（51989236616）：`latest` / `1.0.0`、`full` / `1.0.0-full` 各自是同一份，记的提交都是 4d17ab8；amd64、arm64 在真机器上各起了一遍，四种都健康、出登录页，附带的程序都能跑（`full` 是第一次真的起过，没测它的语音转文字和搜画面）。
  - 临时分支 `test/update-1.0` 和它的运行记录都删了，日志和截图在维护者本机 `work/release-1.0/update-check/`。
- 覆盖留下的事实：已经装上旧 1.0.0 的人不会收到更新提示（版本号一样），看不到入群邀请，要新的得重新下载装一次。换之前的下载次数：Windows 安装包 74、Mac 更新包 23、AppImage 12、dmg 4、deb 2（deb 当晚换过一次，之前还有 7），里面有我们自己测试的几次，多数是真用户。
- 覆盖一个已经发布的 Release：`release-sign-updates.sh` 只认草稿，这次用维护者本机 `work/release-1.0/overwrite/`（`sign-stage.sh` 签名和生成清单，`swap.py` 先传成 `new-*`、核对以后逐个改名，`latest.json` 最后换）。
  GitHub 的下载地址按网址缓存两三分钟，换完等一会儿再核对。**以后能发新版本号就发新版本号。**
- 这次踩的坑：`reqwest` 只写在桌面端的 dev-dependencies 里，`cargo test` 和带 `--tests` 的检查都过、打正式包才编译不过（AGENTS.md 加了不带 `--tests` 的一遍）；公共词表多了几句，插件面板的产物也要重新生成（CI 查出来的）。

### 还欠的、要人做的

- 用户在场的检查 2026-12-25 过了：真键盘撤销、全屏过渡、磨砂菜单都没问题；拖窗口时画面边上的细缝、没东西可撤销时菜单不变灰，用户都接受。
- **1 月 8 日前换微信群的二维码**（见上面）。
- #33（登录 YouTube 时打开的浏览器没走代理，建议按网站设代理）是发布那天开的，还没回。#13 托盘、#29 抖音图文按钮这一版不做，留着。
- README 里 Railway、Cloudflare 的一键部署按钮没放（没有真上去测过，要花钱）。
- CLA 检查（`.github/workflows/cla.yml`）从 2026-12-03 起对外来的 PR 都没启动（`startup_failure`），原因没查（12-27 提了一张单独的任务）：合别人的 PR 之前要手动确认对方签过。
- 官网重新部署前要改掉 `src/site/copy.ts` 里「电脑和手机都能用」。2026-12-30 改了；官网的页面、文章、部署写在 `docs/SITE.md`。

### 1.1.0 以后（没发）

- 2026-12-30 同一位群友换到 1.1.0 还是装不上：截图里他仍在选文件夹的窗口里找 Captae.app（灰的），没去「影片 › Captae」。「浏览器插件」页第三步在 macOS 上改成先教从访达拖进扩展程序页，「在访达中显示」从小图标变成按钮；选文件夹的办法留在后面一句。
  只在演示版里看过 8 种语言，真的 Mac 上没重新点；拖进去这个动作本身 1.1.0 发布前在虚拟机里试过。他的 App 是不是真的 1.1.0 没确认。

### 1.0.0 以后（跟 1.1.0 一起发）

- 2026-12-28 用户群里报的：macOS 上「加载已解压」选不中插件文件夹，它在 Captae.app 里面，选文件夹的窗口里 .app 是灰的。改成拷一份到「影片 › Captae」的 `Captae Extension`（DESIGN 15.4）。
  单元测试在 macOS、Linux 上都过。在 Devin 的 macOS 26 虚拟机（arm64、Chrome 154）里拿 95178f9 编的 App 点过一遍：选文件夹、从访达拖进去、从 1.0.0 换过来、上手引导都正常，插件都连上了。
  那次测出 `followApp` 的一个老毛病（AppImage 也有）：换了新版、Captae 还没打开时，插件拿宿主的版本当成 Captae 已经更新，重新加载到旧文件，这一版就不再试，要手动点「重新加载」。改成先看文件夹里的 `manifest.json` 是不是新版，是才重新加载；用假宿主加 Chromium 对比过。
  525ef56 在虚拟机里复测：Captae 没开时等 3 分钟不动，打开以后不到 1 分钟自己换到新版；上手引导里从访达拖进 Chrome、Edge 都装得上、连得上；从 .app 里直接拖也装得上，所以没拷成时也叫人拖。
  1.0.0 的插件里还是老代码，照群里的 `ditto` 办法装的人更新时碰上了，要手动点一次「重新加载」。
  没测到：Intel 芯片、macOS 15；群友粘贴 .app 里的位置以后窗口自己关掉，虚拟机里没重现（能装上），原因还是没查实。

## 1.0.0 之后：X 图片右键、Instagram 图片帖（2026-12-28，1.1.0）

- X 图片右键「用 Captae 下载」原来存成只有一帧的 mp4，现在存成原图（DESIGN 4 节「理顺链接」那一段）。改在核心库，桌面端要发新版才有。
- Instagram 图片帖有了下载按钮（DESIGN 第 8 节「Instagram 图片帖」）。只改了插件。
- 测过：核心库和插件的单元测试；命令行下真的 X 图片；登录了的 Instagram 真页面上核对了接口、轮播序号和弹窗的容器；完整的点按钮到存盘只在模拟页上走过（真的 Instagram 图片）。
  **改过的插件没有装进登录了 Instagram 的浏览器里点过**。
- 没做：工具栏面板不列 X、Instagram 的图片；粘帖子链接下不了这两家的图片帖。

## 1.0.0 之后：Threads（2026-12-29，1.1.0）

- 粘 Threads 帖子链接能下视频和图片（核心库 `sites/threads.rs`，DESIGN 4.0），桌面端要发新版才有；网页上帖子的操作栏里有下载按钮（插件 `lib/sites/threads.js`，DESIGN 第 8 节）。
- 测过（都没登录）：命令行真的下了一个视频、一条 3 张图的、一条图片视频混着的；插件装进测试用的 Chromium，在真的帖子页、个人主页上看了按钮位置，点按钮存下了 3 张原图，
  视频和混着的帖子菜单能读出清晰度、对得上是哪一个（浅色、深色网页都看了）。
- **没测到**：登录以后的首页信息流、点开大图的查看器、作者不公开的帖子。视频从插件的菜单一路下到桌面端，1.1.0 发版前在 Linux、Windows 真窗口上走通了。
- 没做：个人主页批量下；动图（GIPHY）；工具栏面板不列 Threads 的图片。

## 深色外观（2026-12-29，1.1.0）

用户 2026-12-29：「还有个需求暗黑模式」。设置 › 通用多一行「外观」：跟随系统（默认）/ 浅色 / 深色，桌面端、网页版都有，插件面板跟着系统。做法见 DESIGN 9.5，颜色和写法见 `docs/design/README.md` 第 2 节「深色」。

- 默认跟随系统：系统开着深色的老用户，更新以后打开就是深色的。1.1.0 的更新说明和中英 README 都写了。
- 看过的：演示构建里各页、弹窗、菜单、播放器、剪辑、网页版、插件面板逐张看了深色截图；浅色和改之前逐像素比，17 个画面里 11 个一样，其余只有设置多出来的那一行和零星几个像素。
  Linux 真窗口（Xvfb、WebKitGTK）跑了选深色、选浅色、跟随深色的系统三种，窗口露出来的第一帧就是对的颜色。
- macOS、Windows 的真窗口 1.1.0 发版前看过了，见下一节。
- 没做的：插件注入网页的按钮和卡片、官网、手机 App。`screenshots/` 里的截图还是浅色的，没换。

## 插件面板：抖音视频有封面和标题，小图片也能列（2026-12-30，1.1.0 之后，分支 `claude/project-thread-bnpfzh`）

- 微信群里说抖音页面上插件列出一堆 `stream-…`，没有预览，不知道下哪个；三木说「把小图片也开放一下」（按「小尺寸的图也要能列出来」理解的，没和他确认）。做法见 DESIGN 第 8 节「工具栏面板」。
- 认帖子的那段在真抖音上（访客，推荐流、精选弹窗、单个视频页）对过；整个插件是在模拟的抖音页上走的（真封面、假的宿主），没在登录了抖音的浏览器里点过。推荐流里的图文、直播间那两种格子没遇到。
- 另外修了右键菜单：播放器是 `blob:` 地址时取错了字段，交出去的地址是空的。

## 1.1.0 发版前的合并、测试和修复（2026-12-29，分支 `claude/project-thread-09o581`，PR #41）

用户 2026-12-29：「把所有更新都 check 一次，e2e，bug check……之后出 release」。PR #34 到 #40 合到一起测，再进 `main`。外部贡献的 PR #22 不在这一版里。

合的时候和测的时候改的：

- 依赖：zbus 5.19.1（RUSTSEC-2026-0724）、field-offset 0.3.8（0.3.6 被撤回）。
- X「做成图片」读不到帖子：X 的接口不让未登录的后台读了，改成读网页上显示的帖子（`lib/xcard.js` 的 `readCard`）。在用户登录了的 X 上 9 种帖子都出图了；动图、投票、「复制图片」没测。
- 宽或高是单数的视频（853×480）剪一段、转换时 libx264 直接失败：重新编码前裁掉一行（`ffmpeg.rs` 的 `even_size`）。1.0.0 就有。
- Windows、Linux 播放器全屏时顶上留着标题栏那一条的底色（`player.css`）。1.0.0 就有。
- Windows 上「浏览器插件」页给的文件夹路径带 `\\?\` 前缀，粘进浏览器的选文件夹窗口认不出来（`main.rs` 的 `plain_path`）。1.0.0 就有。
- Instagram 图片视频混着的帖子：看图片时鼠标移到作者栏，会冒出旁边那条没露出来的视频的按钮（`content.js` 的 `clippedAway`）。#37 带进来的，没发出去过。
- 同一处还有两个小的：X 上鼠标停在引用帖上做图，只有引用那条，现在是外面整条；轮播翻走再翻回视频，按钮不出来（`showBox` 里重新量一次位置）。
- 取消正在下的 M3U8 时整个 Captae 退出（`queue.rs` 的 `JobHandle::snapshot`）：任务已经从列表拿掉，正在下分片的线程又来问它，握着队列的锁 `expect`，锁坏掉，界面线程下一次读队列就中止。1.0.0 就有，三个系统都会，分片下得越快越容易碰上。现在问得到拿掉那一刻的样子；真停下来以后再清一次中间目录（`sweep_cancelled`）。改前随机时间取消 0.1 秒就崩，改后连着取消 600 次没事、不留文件。正式打的 Windows 安装程序上又自动取消了 20 次，也都没事。
- 中间目录按播放列表的地址算：主列表和它里面某一档分别加进来是同一个目录，以前取消一个会删掉另一个正在下的分片，1.0.0 就有。现在清理时留着别的未完成任务还在用的目录（`queue.rs` 的 `own_playlists`，测试 `cancel_keeps_playlist_of_other_job`）。
- macOS 跟随系统、中途换了深浅色以后，打开预览或者播放器，窗口边上和侧边栏露出旧颜色：tao 的 `ThemeChanged` 会漏，改成页面定下外观时告诉窗口（`theme.rs` 的 `theme_shown`）。#40 带进来的。
- 审查机器人提的里面对的几处：引用框里的长帖做图只有开头；取消录直播时 Windows 上要多等一会儿文件才放开；X 图片旧地址的 avif、gif。

测了什么：

- 自动测试：核心库、桌面端、服务器、插件（52 条）、语言检查、`cargo deny`，GitHub 的 CI。
- **Linux 真窗口**（容器，Xvfb）：首次启动、Threads 视频和图片、X 右键存图、直链、暂停继续、取消不留残留（直链、M3U8）、转 MP4 / MP3、快速剪、精确剪、播放器和全屏、深浅色。
- **Windows 真机器**（GitHub Actions，Server 2025，用打好的安装程序）：装 1.0.0、下一条、覆盖装 1.1.0、更新说明、素材还在、命令行、深浅色三档（跟随系统来回切）、插件从 Threads 一路下到桌面端、卸载。最后又测了播放器、全屏（顶上没有那条边）、全屏时换外观、取消直链和 M3U8、插件文件夹路径。登录窗口没看过。
- **macOS 真窗口**（GitHub Actions，macOS 26，调试版）：深色、浅色系统启动没有闪一下别的颜色、三档外观、登录窗口、右键菜单、窄窗口。播放器全屏时换外观一直是黑的，退出后底色是新的。「减少透明度」没看过。
- **维护者的 Mac**（访客状态，没登录；另外用 T3 演练过一次打包，`check-bundle` 过了）：小红书视频和图文（图文要有访客 Cookie）、抖音视频和图集、YouTube、B 站、X 图片、Instagram 单图和多图。脚本和截图在维护者本机 `work/verify-1.1.0/`。

没修：macOS 上 853×480 这样的视频，播放器从全屏退出来以后画面右边有一条 1 像素的黑线（画面框和视频比例差不到一个像素，浅色下看得出来），没和 1.0.0 对比过。

没测到：Windows 的登录窗口；macOS 的「减少透明度」；真的 Intel Mac 上的播放器和登录窗口；登录了的 Instagram、小红书、Threads；GitHub 的机器上 YouTube、B 站（机房 IP 被拦）。

在 GitHub 的机器上测真窗口的办法（脚本测完删了，要看翻这个分支的历史 `.github/e2e-tmp/`）：
Windows 用策略 `HKCU\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments` 打开调试端口，Playwright 连上去以后要 `page.emulateMedia({ colorScheme: null })`，不然一直是浅色；
macOS 用调试版的 `CAPTAE_HOME/data/eval.js` 执行网页脚本，libmpv 和附带程序取自上一版的 dmg，系统外观用私有框架 SkyLight 切。

## 抖音 1080p 没声音（2026-12-29，1.1.0 之后，分支 `claude/project-thread-i09lhr`）

- 微信群里有人说抖音 1080p 下来没声音，用格式工厂转一下就有了（没说系统、版本和播放器）。查到两件事，都改了，做法见 DESIGN 4.8：
  看过的 20 条里 1080p h264 那档的声音多半是 HE-AAC v2，下完转成普通 AAC；一分半以上的视频里混着只有画面的格式，原来都标成带声音。
- 用一条真视频（1 分 49 秒，1080×1920）下过：改之前存下来是 HE-AAC v2，改之后是普通 AAC，画面的数据一个字节没变；只留分开的那份时也合得出声音。详情是从浏览器里取的，经本机的假服务喂给命令行。
- 「声音是 HE-AAC v2 造成的」是推断，没在那位用户的环境里确认。Windows Server 2022 上用 Media Foundation 解同一条，两声道都有声音（-10.05 dBFS，普通 AAC 是 -10.04），
  老的 Windows Media Player 打开也不报错；还没找到哪个软件真的放不出来。他升级以后还是没声音的话，要问清系统、播放器，拿到那条链接再查。
- 插件：抖音海外的视频域名 `zjcdn.com` 也算分段的，不再把只有画面的那一份列出来。

## 抖音「只要声音」下的是整个视频（2026-12-30，1.1.0 之后，分支 `claude/project-thread-8ctml0`，叠在上一节的分支上）

- 微信群里有人选「只要声音 · MP3」，13 分 21 秒的抖音视频进度写着 190 MB。确实是把整个 1080p 下下来再抽声音：换算详情时没把单独的声音放进格式表，yt-dlp 只好拿最大的那个带声音的视频。
- 现在有单独的声音就只下它，没有的（多半是一分钟以内的）从 540p 里抽，做法和量到的数见 DESIGN 4.8。
## 1.1.0 之后：ffmpeg 用不了时画面和声音合不上（2026-12-29，还没发版）

微信群里 Windows 用户反馈：YouTube 视频的画面和声音都下完了，最后报「G:\.captae-tmp\…\done\标题.mp4 → G:\标题.mp4: 系统找不到指定的文件」。
原因是 ffmpeg 运行不了：yt-dlp 这时只警告一句，留下两个没合并的文件，退出码还是 0，Captae 去挪那个没做出来的文件。做法见 `docs/DESIGN.md` 的 yt-dlp 一段。

- 那位用户的 ffmpeg 为什么运行不了**没有查到**（可能是杀毒软件，可能是设置里的路径失效）。这次只保证下载能合上；截缩略图、转格式、烧字幕还是要能用的 ffmpeg。
- 测试：`cargo test -p captae-core --test ffmpeg_broken`（要本机有 ffmpeg、ffprobe、yt-dlp，缺了悄悄跳过），`CAPTAE_TEST_PATH_ONLY=1` 让调试版只在 PATH 里找程序。
- Windows 实测（GitHub 的 windows-2025，装官方 1.1.0，存到 G 盘根目录，本机 DASH 视频，不是真的 YouTube）：1.1.0 在 ffmpeg 正常时没问题，删掉或弄坏 ffmpeg 就是上面那句；
  新的命令行两种情况都合得上，接着 1.1.0 剩下的文件重试不用重下。脚本在提交 631371e 的 `.github/e2e-tmp/merge.py`。桌面端窗口没有单独点过。
## 1.1.0 之后：Threads、Instagram 的帖子做成图片（2026-12-30）

- 用户群反馈「推文变成图片用不了，无法读取这则帖子」：那是 1.0.0（12 月 29 日晚上说的，1.1.0 是 30 日凌晨发布的），1.1.0 已经改成从网页读，没有再改。
- 同一位用户要 Instagram、Threads 也能做：加了，做法见 `docs/DESIGN.md` 第 8 节「Threads、Instagram 的帖子做成图片」。
- 实测：真 Threads（没登录，插件装进 Chromium）文字、多图、图片视频混着、链接卡片、引用、深色都出了图、存下来了；真 Instagram 没登录的帖子页出了图。
  登录后的 Instagram 只在信息流和个人主页的弹窗里核对过「按钮放哪、是哪条、接口的数据」，插件没有装进去点过。Threads 登录后的首页、投票帖没看过。

## iOS 快捷指令（2026-12-30）

手机 App 还没发布，先用快捷指令顶上：`apps/shortcuts/`，四个，说明在那里的 `README.md`。没有改桌面端、服务器、插件的代码。

- `build.py` 生成没签名的 plist，`sign.sh` 签名。签名只能在登录了 iCloud 的 Mac 上做，GitHub 的机器签不了（报 must be signed into iCloud）。改了 `build.py` 两边都要重新生成、一起提交。
- 「发到 Captae 服务器」用的是插件那一组接口（`/connect`、`/ext/v1/*`，`docs/DESIGN.md` 17.3），配对码的算法又写了一份，例子和 `ext.rs` 的一样，`test.py` 会查。
- 真系统上才看得出的写法（已经照着改了，以后别写回去）：「如果」里不要用「包含」，运行时会停下来问参数，改用「匹配文本」再看有没有；「哈希值」的输入要接「文本」动作的结果，直接放带变量的文字算出来是空的；装的时候问的密码不能直接填进「通过 SSH 运行脚本」的密码那一格，系统不存，要先放进一个「文本」动作。
- 测过：GitHub 的 macOS 26 上装签好名的文件、真的执行，抖音、小红书、B 站存进了「照片」；服务器那两个对着假服务器配对、发送、看进度、撤销；「发到 Mac」真的用 SSH 连上，交给 1.1.0 的 Captae 下载。`test.py` 里的小解释器对着真的 `captae-server` 也走过一遍配对。
- 没测过：真的 iPhone；令牌存进 iCloud 云盘再读出来（GitHub 的机器没有 iCloud，那几回是换掉这一步测的）；SSH 密钥登录；「发到 Mac」超过 8 秒还没下完的那条提示（只在 `test.py` 和 bash 里走过）。
- GitHub 机器上的测试脚本测完删了，要看翻分支 `claude/project-thread-xy58v3` 的历史 `.github/e2e-tmp/sc/`。

## 去掉赞助片段（2026-12-30，还没发版，分支 `claude/project-thread-p8kl9u`）

微信群用户拿 Downbit 的价格页来问的四项（只下一段、跳过赞助、订阅频道、录直播）里缺的一项。做法在 DESIGN 4.13，只支持 YouTube。

- SponsorBlock 的数据是 CC BY-NC-SA 4.0（不能商用）。Captae 免费、开源，只是替用户查；以后要收费的话先看这一条。
- 真视频在 Mac 上用随 1.1.0 附带的程序测过（命令行，360p）。`0e3GPea1Tyg` 有 6 处赞助：按每一帧画面、每一包声音对回完整的那条，正片没少也没重复，每处结尾多留 0.1 秒左右的赞助，
  一共去掉 61.3 秒；接缝处画面停 0.09–0.15 秒，声音是连着的。`5iPH-br_eJQ` 片头、片尾、自我推广一起去掉也对，MP3 也对。
- 这一次量出一处错：照搬包剪出来的每段多带几帧，字幕按标的时间累加，到结尾早了 0.68 秒。改成导出时量每段从哪开始（`Exported.starts`）。重测：视频的字幕最多早 0.063 秒，不再越差越多，
  MP3 差不到 0.01 秒（按包对齐算，再拿每段第一句的声音核对过）。
- 接缝处 ffmpeg 解码会报一次时间戳重复，播放时有一帧画面次序不对，肉眼看不出，没修。
- 没看过：桌面端真窗口里的设置和「+」菜单（只看过演示界面）。

## 文件信息和自定义文件名（2026-12-30，还没发版）

和别家下载器比下来缺的两项。做法见 DESIGN 4.1「自定义文件名」和 4.14。

- 下完把标题、作者、日期、封面、章节写进文件（`tagging.rs`），默认开；设置 › 下载 ›「文件名」选现成的几种或者自己写（`naming.rs`），默认还是只有标题。桌面端、网页版都有。
- B 站分 P 的标题太长时截前面那段，留住「p19 课本解读」：文件名、下载列表、侧栏、素材库卡片都是（群里反馈一套课三十集截完名字都一样）。文件名还可以选「只要分集名」。
- 带了封面以后原来会出毛病的四处一起改了：剪 M4A（ffmpeg 会卡住不退）、拼接和 MKV 嵌字幕轨（封面变成一路画面）、音频转视频格式。
- 测过：8 种封装写进去再读出来；本机服务上走完整流程（yt-dlp、M3U8、只下一段、同名、再下一次）；容器里的网页版真下了两条 B 站视频，名字、标签、封面都对，封面是 1×1 透明图的那条没写封面。
- 没测：YouTube 真视频的章节（容器里打不开 YouTube，章节是用网页里的 JSON-LD 测的）；视频号真链接；Windows 和 macOS 真机器上访达、资源管理器显示封面的样子。

## 直播间开播自动录（2026-12-30，还没发版）

微信群里要的：没空守着看直播，想自动录抖音、B 站的主播。做法在 DESIGN 4.12「直播间」。

- **真直播间测过**（云端容器，网页版 `captae-server`）：抖音「东方甄选」1080p、B 站「老实憨厚的笑笑」720p（未登录），订阅以后自己开录、停止并保存、接着录、只要声音都过了，文件能放、B 站那条没有缺口。
  录到一半结束 yt-dlp，两分钟后自己接着录下一段；录到一半强关 `captae-server`，再打开时录到的整理好入库，这一场自己接着录。
- **抖音 1080p 那条中间缺了 5 秒**：容器到国内的带宽只比码率（约 8 Mbps）高一点，ffmpeg 赶不上时会跳过分段。在国内网络上还没录过。
- **没等到真的「从没播到开播」**：这一段只有假接口的测试（`live::tests`）。连续录几个小时、桌面端窗口关到后台时的 App Nap 也没测。
- 只要声音的录制如果被强关，整理出来的是 MP4，没有再抽成 MP3（以前录直播就这样）。
- **B 站直播选清晰度以前不起作用**（2026-12-31 修）：各档没有分辨率，选 1080p、720p 都录成最高档；现在按档位补上高度。大会员登录后网站给 4K（3840×2160，H.264 和 HEVC 都有，在真直播间的接口上看过）。
  登录以后在 Captae 里真录 4K、真录低一档，都没测（云端容器里没有登录）；登录了但不是大会员能不能拿到 4K，也不知道。

## 每次下载都问存到哪（2026-12-31，还没发版）

微信群里有人问能不能每次保存视频时都弹出来选文件夹。原来只有一个总的保存位置。加了设置 › 下载 ›「每次下载都问我存到哪」，默认关，做法见 DESIGN 9.6。

- 在 Linux 真窗口（Xvfb）里走过：粘一条链接、选文件夹、下到那里；取消就不下；四条一起粘只问一次；上次选的文件夹记得住；窗口开着时退出，重开后停在列表里，点「选位置」接着下；Captae 最小化时从插件的接口加任务，窗口能弹到前面；关掉开关不再问。
- **没测**：macOS、Windows 的真窗口。macOS 上文件夹窗口是从主窗口顶上滑下来的那种，标题写在里面；Windows 上从浏览器点下载时，系统可能不让 Captae 抢到前面、只在任务栏闪。真浏览器里点插件的按钮也没走，走的是插件用的那个本机接口。

## 关窗口时留在后台、托盘（2026-12-31，分支 `claude/project-thread-m4ah70`，GitHub issue #13）

微信群和 issue #13 都有人要。1.1.0 以前点关闭就是退出，三个系统都没有托盘。做法见 DESIGN 14.9。

维护者没表过态、写的时候定下的：第一次点关闭先问，「以后都这样，不再问」默认勾着；macOS 留在程序坞里，不加菜单栏图标；没有托盘的 Linux 桌面改成最小化。

测了什么：

- Linux 真窗口（容器，Xvfb + openbox）：没有托盘、老式托盘（stalonetray）、StatusNotifierWatcher 三种情况下的弹窗、藏窗口、图标和菜单、退出；藏着时下载继续，播放器和右栏小预览里正在放的、刚点了还没放出来的都停下；
  `--background` 启动；连点关闭、问着时再关；退出后没有留下 aria2c。
- macOS 真窗口（GitHub Actions，macOS 15，调试版）：红灯、⌘W、程序坞图标、全屏时关、藏着时退出、`--background` 启动。
- Windows 真窗口（GitHub Actions，Server 2025，调试版）：窗口按钮和系统的关闭、溢出小窗口里的图标、左键打开、右键菜单退出、`--background` 启动后打开图标收掉、问着时再关。

Linux 包：托盘图标用的库在 deb 里是「推荐」不是「依赖」（见 DESIGN 14.7），AppImage 自己带着。应用内更新上来的 deb 用户没装过它时，关窗口是最小化，
手动 `sudo apt install libayatana-appindicator3-1` 以后就有图标。

没测到：真的 GNOME（装了 AppIndicator 扩展）和 KDE 桌面；Wayland；Windows 10。

测真窗口的脚本测完删了，要看翻这个分支的历史 `.github/e2e-tmp/`。

## 选清晰度和格式（2026-12-30，还没发版）

- 微信群用户要的：下 YouTube 时自己选清晰度和格式，能看到大小、码率。桌面端和网页版输入框的「保存成」菜单多了「选清晰度和格式…」，插件的清晰度菜单多了「全部清晰度和格式（N 种）」，做法见 DESIGN 4.1、第 8 节、9.0。
- 一起修的：「WebM · 最清晰」在 YouTube 上会配上 AAC 的声音，最后合不成文件。
- 没做：工具栏面板、手机 App 里的完整列表；命令行 `captae probe <链接> --json` 能看到 `streams`，但 `captae download` 还不能点名要哪一路。
- 真 YouTube 测试是 `crates/captae-core/tests/streams_live.rs`（默认不运行，用法写在文件开头）。2026-12-30 在 Mac 上用 1.1.0 自带的引擎：jNQXAC9IVRw 的 H.264、AV1、VP9 和「WebM · 最高到」都对；aqz-KE-bpKQ 三次都下到一半被 YouTube 拒绝（403），下完的几路是对的。
- 还没查：那台 Mac 上 403 以后换客户端重新读取，每次都解不开 n challenge，没有一次救回来（yt-dlp 2026.10.26 加自带的 deno）。
- 一起修的：Linux 桌面端（WebKitGTK 2.52）输入框里的菜单和弹层跑到窗口左上角，见 DESIGN 里 `openLayer` 那条。

## 整个合集一起下（2026-12-30，还没发版）

- 微信群里问「一个视频链接下面有很多相关视频，能否支持批量下载」。下单个视频时认出它在哪个合集、播放列表里，任务行、详情、插件菜单里给「下载整个合集」；B 站合集、系列、番剧的条目以前没有标题，现在有标题、封面，多数有时长（手机上还没有）；
  抖音合集链接、YouTube 合辑（`list=RD…`）能列出来。做法和取舍见 DESIGN 4.1、4.8。
- 实测：B 站（云端容器，真链接）从单个视频点「下载整个合集」→ 列出 64 个 → 选两个 → 下完；分 P 自动展开；插件菜单在真的 B 站页面上看过。抖音（维护者的 Mac，命令行）合集 210 条全列出、单个视频认出合集。YouTube 合辑列出 100 条。
- 没测到：番剧的单集认出一季（测试的几个出口都被地区限制，只有单元测试）；抖音合集里选几条真的下完（列条目和下单个视频分别测过）；桌面端窗口里（用的是同一套界面的网页版）；登录以后 B 站空间页是不是就能列。
- 做不到的：抖音、小红书、快手的作者主页。

## 1.2.0 发版前的合并、测试和修复（2026-12-31，分支 `claude/project-thread-3hb59a`）

用户 2026-12-31：「现在开始准备发布吧」。PR #43 到 #65 合到一起测，再进 `main`。外部贡献的 PR #22 不在这一版里（没签 CLA、有冲突）。

合的时候改的：

- 几个 PR 都加了命令，`crates/captae-api/src/table.rs` 现在一共 132 条，`DESIGN.md` 里的数一起改了。
- 去掉赞助片段（#58）和写章节（#59）碰到一起：章节跟着剪掉的部分往前挪，整章被剪掉的不写（`tagging.rs` 的 `chapters_cut`）。
- 中文 README 搬到了 `README.zh-CN.md`（#47），别的 PR 改 `README.md` 的中文都挪过去了。
- 插件面板重新构建了一次；`HANDOFF.md` 里两节放错位置的挪回来了。

合到一起以后才看出来的两个问题，修了：

- 同时开「去掉赞助片段」和写章节时，被剪掉的那段赞助会留下一个零点几秒的章节。现在按原视频的时间算，剩不到 0.1 秒的不写。
- 更新后第一次打开，关掉更新说明马上点关闭窗口，入群邀请会盖在「让 Captae 留在后台吗」上面，再点一次关闭就直接退出了。现在有别的弹窗开着时邀请等它关掉（`lib/community.ts`）。

测过的：

- 编译和自动测试：核心库 688 条、接口 10 条、服务器 33 条、桌面端 / 远程 / 手机核心 76 条、插件 63 条、前端 52 条，8 种语言的词表，网页版、官网、插件面板都构建过。
  手机核心的 `a_server_pairs_by_qr_and_sits_next_to_the_computers` 几条一起执行时偶尔不过（测试之间共用界面语言），单独执行过。
- 真窗口：Linux 在容器里（Xvfb + openbox + stalonetray），macOS 26 和 Windows Server 2025 用 GitHub 的机器。直链、M3U8 选清晰度、文件名带文件夹、每次问存到哪（选、取消）、
  合集挑几个放进同名文件夹、「选清晰度和格式」、清掉失效的素材、第一次关窗口先问、收起来以后接着下、收着时来了要问的下载窗口自己出来、选「退出」不留进程。
  Windows 用的是正式安装包，从 1.1.0 覆盖装上来，旧素材在、弹了更新说明；macOS、Linux 用的是换了标识的开发版。
- Linux 上另外拿真的 B 站分 P 和真的 B 站直播间走了一遍（订阅后自动开录、收进托盘继续录、停止并保存）。

没测到：Windows 上选过「留在后台」以后再关一次（这次只在 Linux、macOS 上看过，Windows 是 #64 里测的），应用内更新（要签好名、公开以后才能测），真的 GNOME、KDE、Wayland，Windows 10，直播间从没播等到开播，登录以后录 4K 直播。

再测的时候留意：

- Windows 的调试端口要在 HKCU、HKLM 两处都写 `Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments`，端口用 9333；只写 HKCU、用 9222 连不上。
- Windows 的文件夹窗口里打完整路径，第一次回车只是进到那个文件夹，再按一次才选中；已经在那个文件夹里时直接按回车。

## iOS 完整版：手机自己下 YouTube、B 站这些网站（2026-12-31，还没发，分支 `claude/project-thread-cwifcm`）

用户定的：做 TestFlight 内部测试版，再在 GitHub 放一个 IPA 让用户自己签名安装（推翻 12-03 的「iOS 完整版不做」）。不交 App Store。做法见 DESIGN 18.11，编法和出包的命令也在那里。

测过的（2026-12-31）：

- **iPhone 17e 模拟器（iOS 27.0，GitHub 的机器，调试版）**：抖音两条视频（一条第一次网页没给信息，自己重开一次读到了）、一套 6 张图集，TED、Streamable、M3U8（488 MB）、直链，都下成并存进相册；
  标题和封面写进文件、HE-AAC v2 转普通 AAC 也走通了。引擎第一次打开 0.3 到 0.6 秒，整个 App 最多用 500 MB 内存。B 站、小红书、抖音的登录页（或验证页）和「已登录的网站」看过截图。
- **Linux 上同一份引擎**（`tests/embedded_live.rs`）：B 站、Streamable 等真下过。
- **IPA**：不签名的 Release 归档，42 MB（装好 124 MB）；`check-privacy.py` 都对得上；上架版照旧编得过，里面没有引擎。
- 测试：核心库、命令行、服务器、配对、手机核心都过（核心库里 `env_for_children` 在云端容器里一直不过，和这次无关）；iOS 文字表 494 条 0 问题。

- **真 iPhone（iPhone Duo，iOS 27.3，调试版，2027-01-01）**：YouTube 一条（19 秒的视频，19 秒下完）、B 站两条（没登录，864×1920 的 8 MB 用 11 秒，1080×1920 的 88 MB 用 63 秒），都下成，App 记的是存进了相册；B 站两个文件拉回 Mac 从头到尾解码过，画面和声音都没报错。
  引擎打开 0.11 秒，后台接着下的任务系统收下了（没真的切出去试）。B 站开始时显示的大小（4.2、36.9 MB）比实际小一半多，下载中会变成对的，原因没查。

没测到：小红书（云端打开笔记一律回 404，模块接上了）；抖音在真 iPhone 上；
真的登录一次；下载中切到后台（真机上只看到任务申请成功）；4K 合并时的内存；AltStore、SideStore 重新签名以后能不能打开；从别的 App 分享 YouTube 链接进来（扩展里没有引擎，只收下链接，审查时才发现原来按钮点不了，改完只编过）；图集存到「文件」以后逐张删。

模拟器上怎么测：调试版带启动参数 `-captaeAdd "<链接> <链接>"`（打开就下）、`-captaeLogin <网站代号或链接>`、`-captaeLogins YES`。当时的脚本和流水线测完删了，看这个分支历史里的 `.github/ios-full-tmp.py`、`ios-full-tmp.yml`（提交 d6a73ad）。
GitHub 的机器上模拟器启动要两三分钟，`simctl` 会卡死，每条命令都要限时。

真 iPhone 上怎么测：调试版用 `xcrun devicectl device process launch --terminate-existing --console -e '{"OS_ACTIVITY_DT_MODE":"enable"}' -- app.captae.mobile -captaeAdd "<链接>"` 打开，日志直接出来；第一次没带日志那几个选项时任务没加进去，原因没找到。结果从 App 的目录里拉 `queue.json`、`library.sqlite` 看（别拉 `secrets.json`，里面是登录）。
Xcode 没登录开发者账号时，用通配描述文件（`ZA795Q8H86.*`）加一份空的权限文件也能签、能装，但没有 App Groups，分享扩展交不了链接给 App。要测分享扩展，得先在 Xcode 的 Settings › Accounts 里登录。

IPA 平时用 GitHub 上手动触发的「iOS 完整版」流水线（`.github/workflows/ios-full.yml`）编，20 到 35 分钟，编好在那次运行的产物里，不会自己发出去。

发之前还要维护者做的（都要 Apple 账号，或者要当面点头）：

1. App Store Connect 里建 App 记录（包名 `app.captae.mobile`），开发者后台给 `app.captae.mobile`、`.share`、`.live` 开 App Groups（`group.app.captae.mobile`）。
2. 在登录了账号的 Mac 上 `scripts/mobile/build-ipa.sh testflight`，拿出来的包用 Transporter 或 Xcode 上传。只能给内部测试员（App Store Connect 里的用户），每个构建 90 天过期。
3. 真 iPhone 上接着过：B 站登录后的高清、抖音、小红书、切到后台接着下、从别的 App 分享进来（YouTube 和没登录的 B 站 2027-01-01 过了）。
4. IPA 放上 GitHub Releases，README 里「手机和 iPad」一节跟着改。1.2.0 的桌面端还没有「手机」这一组设置，配对电脑仍然用不了，说明里要写清楚。

另外发现：Android 完整版的 `build-ffmpeg.sh` 里两个输出格式的名字写错了（`s16le`、`f32le` 应该是 `pcm_s16le`、`pcm_f32le`），configure 不报错、只是没编进去，用到裸 PCM 的地方（波形）会失败。脚本已经改了，2027-01-01 重编 Android 引擎时带上了。

## Android 完整版：登录网站、抖音、小红书（2027-01-01，还没发，分支 `claude/project-thread-eohtq9`，接在 iOS 完整版后面）

用户要的：iOS 完整版那些，安卓手机上也要有。做法见 DESIGN 18.12。玻璃还是 `:glass`（和维护者另一个项目里的同一套，参数一样），没有换。

测过的（2027-01-01 夜里，维护者 Mac 上的后台模拟器，Android 17，家里的网络，出口在美国，没登录任何网站）：

- **调试版**：YouTube 两条（19 秒的 `Me at the zoo`、一条 1080×1920 的 Shorts）、B 站两条（66 秒和 204 秒，都是 1080P）、抖音一条视频（1080P）、两套图集（10 张和 3 张，一张不少），都下成并存进相册，拉回 Mac 从头到尾解码没报错。一条 19 秒的 YouTube 从点下载到存好 16 秒。
- **登录页**：YouTube、B 站、抖音、小红书都打得开，抖音的登录框要等二十秒左右才弹出来。小红书打开时网页会盖住标题栏，改成标题栏画在网页上面。中间试过用 `clipToBounds` 挡，正式包里点「登录」会闪退（页面滑进来的头一帧裁剪区域是空的，系统画 WebView 时空指针），别改回去。
- **正式包**（R8，测试签名）：用系统分享交链接。YouTube 8 秒、B 站 66 秒那条 23 秒、抖音视频 36 秒、抖音图集 3 张 7 秒，都下成、存进相册，解码没报错。
- 修完登录页闪退、重下存相册的那个包：四家登录页各开关 6 次没有闪退（加 `clipToBounds` 的那个包 17 次全闪退）；相册里删掉再下会重新存，没删再下不会多一份；杀掉重开任务和素材都在。分享卡片还在读链接时约 5 秒就能点「下载」，这条是在前一个包上看的。
- **正常的证书被当成吊销**（GitHub 的模拟器先碰到的）：Let's Encrypt、Google Trust Services 的证书不写 OCSP 地址，吊销列表一下不到，直链和 M3U8 就报 `Revoked`；正式包在网络正常时没事，把吊销列表的域名挡掉也会这样。加了 `revoked.rs` 和 `CaptaeTls.notRevoked` 再查一遍（DESIGN 里「系统说已吊销时再查一遍」）。之后的正式包上：吊销列表连不上、一直超时都下成了（超时的那次读信息多等十几秒），`revoked.badssl.com` 照样拒绝；YouTube、B 站、抖音各重下一条都成，四家登录页各开关 1 次没闪退。
- **刚开机第一次读抖音会失败**：上面那个包在模拟器刚开机、App 数据清空时试 4 次败 2 次（网页一直没给回应）；加长到 45 秒、不下图以后 3 次还是败 2 次，原文是 `Blocked by ArgusSecurityPlugin Sign Invalid`。改成第 1、3 次打开时不加载签名脚本 `bdms`（DESIGN 18.12）：刚开机连试 5 次都成，每次十几秒读到；容器里的 Chromium 同时段对比，照常加载 9 次败 3 次，挡掉 14 次都成。次数不多，抖音以后变了还可能再出现。
  这个包上抖音图集、YouTube、B 站各一条都下成，抖音登录页正常，从上一个包覆盖安装后任务和素材都在。给维护者试装的就是这个包。
- GitHub 的模拟器（没有显卡，很慢）：直链、M3U8、TED、抖音视频和图集五条都下成。这是改 `bdms` 之前的提交（3ae3108）上跑的。
- 抖音分享卡片的标题有时显示成网址（预览读不到），不影响下载；这段在核心库里，iOS 共用，没在 iOS 上专门看。失败的任务重开后排到列表最底下。
- 测试：`captae-mobile`、`captae-remote`、核心库里登录和小红书的那几条、App 的单元测试都过；8 种语言的文字表 0 问题。

没测到：真手机；手机上没有可用 WebView 时退回「去配对」（模拟器里停用不了 WebView，只有代码）；真的登录一次（只看过登录页打得开）；小红书真下一条（没登录时网站不给，App 提示去登录，和 iOS 一样）；人机验证；代理；切到后台接着下；Android 8 到 16；大陆的网络。

小红书的笔记用手机 User-Agent 打开，不登录也能看到图和视频的地址（2027-01-01 在同一台 Mac 上用 curl 看到的），现在核心库没走这条路，以后可以试。

安卓的发布密钥还没建。给维护者试装的那个包用的是一把临时的测试密钥，以后换成正式密钥的包装不上去，要先卸掉试装的那个。

## 目录

```
crates/captae-core        核心库
crates/captae-cli         命令行 captae
crates/captae-api         后端接口（HTTP + WebSocket）和入口权限表，桌面端、手机、服务器共用（1.0）
crates/captae-server      自己部署的网页版的服务器程序（1.0）
crates/captae-remote      电脑和手机之间的协议：电脑上的服务、手机上的客户端
crates/captae-mobile      手机 App 里的 Rust 核心（UniFFI 绑定）
apps/desktop/src-tauri    桌面端 Rust 外壳（Tauri 2）
apps/desktop/src          桌面端界面（React）、网页版的界面（src/web/）和插件工具栏面板的源码
apps/ios、apps/android    手机 App（SwiftUI、Compose）
apps/shortcuts            iOS 快捷指令（生成脚本、签好名的文件）
deploy                    网页版的部署：docker/（镜像、compose、示例）、railway/、cloudflare/（1.0）
extension                 Chrome 插件（工具栏面板是构建产物，提交进仓库，不用构建就能加载）
skills/captae             AI 助手的 Skill
scripts                   build-release.sh（打正式安装包）、fetch-sidecars.sh（准备附带程序）、check-bundle.sh（检查安装包）、gen-licenses.py（汇总依赖许可证）、captae_whisper.py（语音识别）
licenses                  附带程序和第三方组件的许可证、源码地址（打进安装包）
docs                      DESIGN.md、MOTION.md、I18N.md、LICENSING.md、DEPLOY.md（中英两份），design/（界面规范）
screenshots               新界面的演示版截图
keys                      插件 ID 私钥（不进仓库，见下文）
```

`work/`（计划、实测记录、测试脚本）只在维护者本机，不进仓库。

## 构建和运行

需要 Rust（1.93.1 编译通过）、Node（26 编译通过，构建界面用），跑端到端测试还要本机有 ffmpeg、aria2c、yt-dlp（`brew install ffmpeg aria2 yt-dlp`）。

```
cd apps/desktop && npm ci                     # 第一次：装界面的依赖
cargo test -p captae-core                     # 核心库单元测试 + 端到端
cargo test -p captae-desktop                  # 桌面端：命令白名单、登录窗口规则、路由
cd apps/desktop && npx tsc --noEmit -p .      # 界面类型检查
cd apps/desktop && npm run build:mock         # 演示构建：dist-mock/index.html，浏览器里带 ?mock 打开
cargo run -p captae-cli -- mcp --stdio        # MCP 服务器
```

开发版桌面端**一定要换标识、设测试数据目录**再跑（原因见 DESIGN 第 11 节）：

```
TAURI_CONFIG='{"identifier":"app.captae.dev"}' cargo build -p captae-desktop
CAPTAE_HOME=<测试目录> target/debug/captae-desktop
```

测试数据目录的 `data/settings.json` 写 `{"autoUpdate": false}`。实测「发给 AI」时另设 `CAPTAE_TEST_NO_CLIPBOARD=1`（调试版才有，不写系统剪贴板）；台前调度开着时设 `CAPTAE_TEST_ONTOP=1`。
**在别人正用着的电脑上实测**（测试版的窗口要是浮到屏幕上，会被当成自己的 Captae 来用，第三轮出过一次）：测试版放进 Info.plist 写了 `LSUIElement` 的外壳、编译时让主窗口一开始就隐藏、
一律 `--background` 启动、设 `CAPTAE_TEST_NO_SHOW=1`、不设 `CAPTAE_TEST_ONTOP`、不往 `login-test.json` 写 `{"top": true}`，核对用 `eval.js` 读页面；停的时候用 osascript 正常退出。细节见 DESIGN 第 11 节。

插件：在 `chrome://extensions` 打开开发者模式，「加载已解压的扩展程序」选 `extension/`。插件 ID 由 manifest 里的 `key` 固定为 `docjnhebpmdchlahmhkjladmehlcfkcp`，和宿主清单里的一致。
对应的私钥在 `keys/extension-key.pem`，只有打 .crx 包时才需要；`keys/`、`*.pem` 在 `.gitignore` 里，不要提交。

## 打包

```
cargo install tauri-cli --version "^2.12" --locked   # 只需一次；要 2.12 以上（应用内更新的签名，DESIGN 第 15 节）
scripts/build-release.sh                      # fetch-sidecars.sh → cargo tauri build（.app）→ 有证书时 sign-macos.sh 重签、交给 Apple 公证 → dmgbuild 做 dmg（有证书时也签名、公证）→ check-bundle.sh，编译时去掉本机路径
scripts/render-dmg-background.sh              # 改了安装包窗口的背景页或 layout.json 以后重新截背景图
```

产物在 `target/release/bundle/dmg/`。2026-11-24 18:51 打的最终安装包 `Captae_0.2.0_aarch64.dmg`（Developer ID 签名、Apple 公证）：

- 安装包 153.2 MB，装好约 355 MB（yt-dlp 带的 Python.framework 恢复成符号链接，少了 3 份 14 MB 的副本）；附带 yt-dlp 2026.10.26、deno 2.9.8、ffmpeg / ffprobe 9.0.2（带 libass）、aria2 1.37.0、captae 0.2.0，
  在干净的 PATH、看不到 Homebrew 目录的环境里都跑得出版本，deno 能跑 JS，117 个程序和库的加载路径里没有 Homebrew 的目录。安装包里没有演示数据（前端只嵌了上手引导的四张剧照）、没有调试钩子；
  插件文件夹、`licenses/`、`THIRD_PARTY_NOTICES.md` 和仓库一致。用 `scripts/build-release.sh` 打的，桌面端和命令行里都没有本机主目录的路径（原来各有 1063、744 处）。
- 签名和公证：整个 app 和里面 117 个程序和库都是同一个团队的 Developer ID 签的，开着 hardened runtime、带时间戳；app（打成 zip）和 dmg 各交给 Apple 公证一次，都是 Accepted、0 条提醒，
  公证结果钉在 app 和 dmg 上。`spctl` 对 app 和 dmg 都是 accepted（Notarized Developer ID），Apple 的 `syspolicy_check distribution` 说可以发布。`scripts/check-bundle.sh` 全部通过、提醒 0 条。
- 用包里的命令行（复制出来、设测试数据目录、看不到 Homebrew 的目录）下 YouTube、B 站、直链、本机 M3U8 各一段样片，都成功，用的是包里的 yt-dlp 和 deno；
  另外完整下载两条直链（本机 http、w3schools 的 https 样片），走的是包里的 aria2c，也都成功。
- **11-24 之前打的 0.2.0（09:27 用 Tauri 打的、17:48 本地签名的）有个问题**：附带的 aria2c 在没装 Homebrew 的 Mac 上一启动就退出（它带的 libcrypto 把 OpenSSL 模块目录写死在打包那台电脑的 Homebrew 里），
  https 直链也校验不了证书，直链下载、录电台都用不了。维护者的电脑上装着 Homebrew，原来的检查一直测不出来。18:51 这份修好了，做法见 DESIGN 4.3；检查脚本、回归现在都在看不到 Homebrew 的环境里跑附带程序。
- 打包时 `cargo tauri build` 会核对前端 `@tauri-apps/api` 和 Rust `tauri` 的小版本（现在都是 2.11），不用再加 `--ignore-version-mismatches`。
- 要用 `scripts/build-release.sh` 打包：Rust 默认把源码路径写进程序（依赖在 `~/.cargo/registry/src/<镜像>/` 下），直接 `cargo tauri build` 打出来的程序带着打包人的用户名和用的 crates.io 镜像；
  脚本编译时用 `--remap-path-prefix`（C 代码用 `-ffile-prefix-map`）去掉，`check-bundle.sh` 会检查程序里还有没有主目录的路径。
- 本地签名靠 `tauri.release.conf.json` 的 `bundle.macOS`：`"signingIdentity": "-"` 加 `"hardenedRuntime": false`（理由见 DESIGN 第 12 节）。
- 钥匙串里有「Developer ID Application」证书时，`build-release.sh` 自动用 `scripts/sign-macos.sh` 整个重签（签完在 hardened runtime 下把附带程序都跑一遍）、交给 Apple 公证、钉上结果。
  公证凭据是 `~/.appstoreconnect/private_keys/AuthKey_*.p8` 加 `keys/notary.env` 里的 Issuer ID（`keys/` 不进仓库）。没有证书就照旧只做本地签名，下载的人第一次打开会被系统拦。做法见 DESIGN 第 12 节。
- 安装包窗口（11-24 用户提的）：不再用 Tauri 的 dmg 脚本（AppleScript 排版、要人看着屏幕，0.2.0 第一次打的是默认白窗口），改用 dmgbuild 直接写 `.DS_Store`；
  窗口是轻玻璃加一条开放电影剧照的「胶片」，做法见 DESIGN 第 12 节，`check-bundle.sh` 第 8 项核对。
- 版本号在四处，一起改（1.0 起手机 App 和服务器镜像也读第一处，不用另改，见 DESIGN 18.10）：`Cargo.toml`（`[workspace.package]`，各个 crate 跟着走，命令行和 MCP 报的版本也是它）、`apps/desktop/src-tauri/tauri.conf.json`（安装包和 Info.plist 的版本）、
  `apps/desktop/package.json`（`package-lock.json` 跟着 npm 更新）、`extension/manifest.json`。

## 测试状态（2026-11-24，macOS / Apple Silicon）

- `cargo test -p captae-core`：208 个单元测试 + 1 个端到端，全过（端到端在装了 ffmpeg、aria2c、yt-dlp 的机器上真的下载、转换、剪辑、拼接、嵌字幕）；`cargo test -p captae-desktop`：8 个全过；`cargo build -p captae-desktop` 没有警告（数字是多语言合并以后的）。
- 界面：`tsc` 没有错；演示构建上下载页检查 34 项、素材库 47 项全过（维护者本机的 Playwright 脚本）。
- 最后一轮实测（测试版都藏着窗口，本机测试网站）：
  - 收到 SIGTERM：直链下载中 0.13 秒退出，aria2c 跟着结束、`control.json` 删了；录本机直播（M3U8 引擎）、yt-dlp 起 ffmpeg 录直播时发 SIGTERM，整棵进程树都结束，下次打开把录到的部分整理好进了素材库。
  - 直播不算「下载过了」：插件在本机直播上录一次以后，按钮、清晰度菜单、工具栏面板、复制链接的提示都不说「下载过了」；同一套测试里普通视频下过以后四处照旧说「下载过了」。
  - 命令行两次 Ctrl-C：M3U8 引擎和 yt-dlp 两条路都打印「原始数据留在 …，7 天后会自动删掉」；时间改到 8 天前以后启动时删了；queue.json 里还等着整理的那份 8 天前的也没删，桌面端打开后整理好了。
  - 旧数据升级：用 9 月的旧版命令行造数据（3 个文件分在影片、音乐、自选文件夹，标签，改过的设置，一个下到一半的任务），新版打开：素材、标签、设置都在，缩略图和文件都能显示，没下完的任务接着下完。
    新版写过以后旧版命令行照样能读、能加标签、能下载；但旧版命令行一下载就会把 `queue.json` 换成它自己的任务（新版暂停着的任务从列表里没了，下到一半的文件还在）。
    旧版在设置里改任何一项会按旧的字段重写 `settings.json`，新版才有的几项（自动更新、代理、读浏览器登录状态）回到默认（读旧版代码得出，旧版桌面端和正式版标识相同，没运行）。
  - 插件回归（Chrome for Testing 无界面 + 测试版）：带登录状态 10/10、录直播 11/11、下载 6/8、面板 9/10；没过的三项都是「窗口从隐藏变成显示」——测试版故意不显示窗口，按接口核对过跳到哪一页、选中哪一条。
- 几百个网站实测（第一轮 682 条链接、251 个网站，一条海外的移动网络）：「公开、无 DRM、Captae 声称支持」的 204 条，第一次就成功 157 条（77.0%）；
  修完 19 类问题后按同样算法估算 165 条（80.9%），失败里「未知」从 20.1% 降到 0.2%，YouTube 公开链接 19/19（修完只跑了一轮）。
  还失败的 39 条：附带的 yt-dlp 跟不上网站改版 21 条（界面引导用浏览器插件）、要人机验证 9 条、这个网络和网站当时的状态 9 条（限流、地区限制、海外限速）；Captae 自己的问题在这 204 条里没有剩下的。
  离计划的验收标准（第一次就成功 ≥ 95%、YouTube 连测 3 轮 ≥ 98%）还差，见下面「等决定的事」。
- 多语言（演示构建，无界面 Chrome）：中文界面和改之前逐页对比（38 个页面和状态），除了新加的「通用 › 语言」一行、插件面板「拖进 Applications」那句，一字不差；
  8 种语言都没有页面报错，比中文多出来的截断逐个修了（剩下的是读屏用的隐藏文字和本来就省略的长网址）。换语言时设置弹窗不重播进场动画、焦点留在语言那一栏、倒计时圆环按剩下的时间接着走（逐帧核对过）。
  插件网页部件在假 chrome 接口上中英文各走了 33 个状态；命令行用 `CAPTAE_LANG=en` 和中文各跑过一遍。
- 插件：计划里的 11 项在 Chrome for Testing + 测试宿主上逐项实测通过，集成那一轮又回归了 9 轮（B 站开着登录状态真的下完 480p）；后台逻辑另有用假 chrome 接口跑真代码的测试。
- 登录窗口：在开发版真窗口里测过 B 站、X、YouTube、本机测试网站（用假的登录 cookie，没有登录任何真账号）：判断登录成功、关窗、重试、退出、清除、网站那块调不了 Captae 的命令、拦截规则。
- 录直播：本机的直播 HLS、yt-dlp 能认的直播流、电台流三条路都录过、停止并保存过，YouTube 真直播录过一次。

## 没做完、做不了的

- **真窗口里的检查没做完**：最后几轮测试时屏幕一直锁着，真窗口截图没拍成。磨砂玻璃在 WKWebView 里的样子（菜单、右键菜单、小弹层、多选工具条，底下有内容在动时）、
  状态互换 4px 模糊在 120Hz 屏上的观感、素材库用真文件时缩略图淡入、提示条浮在设置弹窗上，要在真窗口里看。无界面浏览器（Playwright 的 WebKit）的截图不画 `backdrop-filter`，代替不了。
- **给真人测试版之前要请人做的**：在登录窗口里登录 YouTube、B 站、X 各一次，下一个要登录的视频（看 Google 在密码那一步拦不拦内嵌窗口）；设置里打开「也读取浏览器里的登录状态」试 Chrome、Safari；
  在自己的浏览器里装插件走一遍。出测试版前想好怎么不碰正在用的 Captae 的数据（备份数据目录，或者用单独的标识）。
- **网站实测**：第二轮全量回归和 YouTube 连测 3 轮还没跑（等定在什么网络下测）。
- **多语言没在真窗口里看过**：换语言在 WKWebView 里的样子、macOS 菜单栏跟着换（只有单元测试）、`CFBundleLocalizations` 让文件选择窗口用对语言，要装上新版才看得到。
- 多语言的小缺口：后端已经生成的文字（下载记录、错误说法、任务标题、通知）按生成那一刻的语言，换语言以后旧的不变；换语言时正显示的提示条会消失（界面整个重新挂一次）；
  macOS 菜单栏里系统自己加的几项（开始听写、表情与符号）跟系统给 Captae 选的语言，在 Captae 里另选语言时不跟着换。手机端（`apps/ios`、`apps/android`）的界面文字不在这次范围里。
- 自己从源码打、没有 Developer ID 证书的包没有公证：第一次打开要到「系统设置 › 隐私与安全性」点「仍要打开」。正式发布的包签名、公证见上面「打包」。
- macOS 到 1.0.0 只有 Apple Silicon 的包。Intel 版的打包流程 2026-12-28 做好了（没有搜画面，做法见 DESIGN 第 12 节），1.1.0 是第一个带 Intel 包的版本：签名、公证（`release-macos-intel.sh`）走通了，在 GitHub 的 Intel 机器（macOS 15）上全新装、打开、退出都正常。Intel 上的播放器、登录窗口、应用内更新还没测过。Windows、Linux 见上面「Windows / Linux 版」。Firefox 不做。
- 附带的 aria2c 由 `scripts/fetch-sidecars.sh` 从官方源码包编（和 Linux 版同一组源码包，按 `fetch-sidecars.sh` 的 `MACOS_MIN` 编：0.4.0、0.5.0 是 macOS 12.0，1.0 起是 12.3；需要 `brew install pkg-config`）；0.3.0 及以前拷的是 Homebrew 版，只能在 macOS 26 以上运行（issue #3）。ffmpeg 来自 ffmpeg.martin-riedl.de（带 libass；Homebrew 的 ffmpeg 没有 libass）。
- GPL 源码（2026-11-26 定）：每个版本的 Release 页附上 FFmpeg、aria2、yt-dlp 对应版本的源码包，`licenses/README.md` 里「三年内可索取」的书面承诺也保留，兜底 FFmpeg 静态链接的各个库。
- 打赏入口没加。CI 在 `.github/workflows/`：`ci.yml`（核心库测试、界面类型检查、词表、插件面板产物）、`release-winlinux.yml`（手动运行，打 Windows / Linux 包并挂到 Release）、`cla.yml`（贡献者协议）。
- 直播还没开始时（`live_upcoming`）只给出开始时间，没有「开始后自动下载」。抖音、B 站的直播间可以订阅，开播了自动录（见「直播间开播自动录」）；YouTube 的预约直播还没有。
- **抖音视频由桌面端在看不见的网页里读**（2026-11-28，做法见 DESIGN 4.8）：yt-dlp 2026.11.23 的抖音提取器读不了（抖音要网页自己算的签名参数，不带就 403，cookies 多新都一样），
  测试者遇到的「去验证」点「完成」以后照样失败就是这个原因。现在桌面端静音打开视频页、接住网页自己请求到的详情，再交给 yt-dlp 下。macOS 上实测：测试者那条短链、另一个视频，
  同时加、指定和不指定清晰度、本机控制接口读清晰度都通（1080p h264 + aac）。抖音有时拦下网页自己的请求（「Sign Invalid」），会自动重开，3 次都不行才报「要验证」。
  没有桌面端的地方还是读不了：命令行 `captae probe` / `download --sample`、桌面端没开时 MCP 和插件宿主自己读。Windows、Linux 只过了编译，没在真系统上跑。
  （1.0 改了：没有桌面端时用附带的 deno 运行抖音自己的签名脚本再直接请求，命令行读得了，见上面 1.0 一节的 E 和 DESIGN 4.8。）
  以后 yt-dlp 自己修好了抖音，可以去掉 `ytdlp::probe_url` 开头那一句，回到 yt-dlp。
- 微信视频号暂不支持（yt-dlp 没有，视频还有加密）；图片帖（小红书图文、抖音图集、Flickr……）桌面端不下，提示用插件在网页里下。Archive.org 借阅制条目、X 敏感内容推文报「没有视频」（分不清）。
- 插件里「电脑上还没有 Captae」的卡片和面板有「下载 Captae」按钮，打开 GitHub 上最新的 Release。插件没上架商店（Chrome 网上应用店不允许能下载 YouTube 的插件）。
- 系统开了 PAC 自动代理时按直连处理（三个系统都是）。
- 直链下载在服务器不回 Content-Length 时，队列里的大小先显示 0，下起来后才更新。素材库「移到废纸篓」是 6 秒后才真的移（这 6 秒里退出 Captae，文件不动）。
- AI 助手看不到 cookie，但它发起的下载交给桌面端时，和其他任务一样会用 Captae 里登录过的网站的登录状态（设置和上手引导里也是这么写的）。
- 录直播的原始数据保留 7 天：AI 助手在桌面端没开时让 MCP 自己录、录到一半 MCP 进程被关掉，yt-dlp 的中间目录（保存位置下的 `.captae-tmp/…`）没有人记下，不会被自动删（M3U8 引擎的在数据目录里，按名字照样会删）。
  第三轮测试版录的直播在素材库里没有 `live` 标记，照旧算「下载过了」（9 月版不能录直播，用户的数据里没有这种）。
- 命令行把下载交给桌面端、桌面端中途退出时，命令行报的是网络库的原文（`error sending request for url …`），还没换成一句中文说法。
- 旧界面存在 WebKit 本地存储里的小偏好（上手引导看过了、上手清单、侧栏收起），新界面第一次打开时会搬过来（`lib/prefs.ts`）。键名对过：9 月的 0.1.0（提交 ba4b70e）存的是
  `captae2:obSeen`、`captae2:ob`、`captae2:sideOff`，和迁移的一致；真的搬没搬过来要装上新版才看得到（测试版的标识不同、存储也不同）。

## 等决定的事

- 附带的 yt-dlp 已经读不了的网站算不算进「声称支持」的分母（不算的话维护一个「已知读不了」的名单，读取前直接引导用插件）。
  2026-11-26 定：第一次就成功 95% 不拦公开发布，作为以后的目标。
- 图片帖要不要加下载引擎支持（gallery-dl 是 GPL，要单独核对能不能随包分发），还是一直靠插件。
- 下一轮网站回归在什么网络下测（这一轮用的海外移动网络，Vimeo 等被运营商劫持、不少网站有地区限制）。
- 安全扫描：2026-10 那次扫的是 9 月版代码（ba4b70e），现在的代码还没重扫（维护者说以后再跑）。1.0 把那次还在的 10 条修了；2026-12-08 在 1.0 候选版上又扫了整个仓库，27 条修了 23 条，剩 4 条只和手机有关（见「修 issue、推迟手机版、准备发 1.0」一节的「安全扫描」）。

## 公开发布（2026-11-26 定）

- 原来的私有仓库改名 `sol1560/Captae-archive` 原样保留（含 `devin/*`、`wip/*` 分支和两个 PR）；公开的 `sol1560/Captae` 只有一个干净的首个提交（旧提交的 LICENSE 是 MIT，不公开）。
- 三个平台一起发：macOS 本机打包、签名、公证；Windows、Linux 用 `release-winlinux.yml` 在 GitHub 的机器上打，检查脚本过了才挂到 Release，安装包不签名（README 写明）。
- 翻译先发 AI 翻的版本，README 写明欢迎纠正。
- 用真账号在登录窗口里登录 YouTube、B 站、X 只能维护者自己做，还没做（见上面「给真人测试版之前要请人做的」）。
- 2026-11-27 发布了 v0.2.0：https://github.com/sol1560/Captae/releases/tag/v0.2.0 （dmg、Windows 安装程序、deb、AppImage、4 个 GPL 源码包、SHA256SUMS.txt）。
  三个平台的检查脚本都通过（Windows 两条提醒是没签名）；CI 通过。
- 2026-11-28 发布了 v0.3.0：https://github.com/sol1560/Captae/releases/tag/v0.3.0 （dmg、Windows 安装程序、deb、AppImage，四个平台的应用内更新包和 `.sig`、`latest.json`，
  4 个 GPL 源码包（附带程序版本没变，沿用 0.2.0 的）、SHA256SUMS.txt）。这一版合进了原生下载按钮、存网页和复刻整站、素材库分类、应用内更新，各自发版前独立审查过、问题修完；
  三个平台的检查脚本都通过（Windows 两条提醒是没签名），CI 通过，`release-sign-updates.sh` 先 `--no-upload` 演练再上传。发版过程记在维护者本机 `work/release-0.3.0/PLAN.md`。
  0.3.0 是第一个带应用内更新的版本：0.2.0 的用户要手动装一次，从 0.3.0 起靠 `keys/updater.key` 签的更新包自己更新（钥匙丢了就再也发不出能装上的更新）。
- 0.3.0 以后、还没发版的（2026-11-29）：macOS 版附带的 aria2c 改成从源码编（issue #3：0.3.0 带的 Homebrew 版只能在 macOS 26 以上运行，15.7.8 上一启动就报 `Symbol not found: _pipe2`）；
  Info.plist 的最低系统从 Tauri 默认的 10.13 改成 12.0（附带的 ffmpeg、deno 本来就要求 12.0）。发下一版时注意：macOS 11 上装着 0.3.0 的人收到应用内更新以后会打不开
  （更新不看系统版本），Release 说明里写一句；aria2 静态链接的库和 Linux 版是同一组，源码地址写在 `licenses/aria2/SOURCE.md`，源码包照旧只附 aria2 本身。
- 2026-11-30 发布了 v0.4.0：https://github.com/sol1560/Captae/releases/tag/v0.4.0 （标签指向 76784d4；dmg、Windows 安装程序、deb、AppImage，四个平台的更新包和 `.sig`、`latest.json`，
  4 个 GPL 源码包（附带程序版本没变，沿用 0.2.0 / 0.3.0 的）、SHA256SUMS.txt，共 15 个文件）。macOS 包用 76784d4 本机打的（公证 0 条提醒、check-bundle 全过），
  Windows / Linux 是 release-winlinux.yml 46388813227 按标签打的（检查都过，Windows 两条提醒是没签名）；`release-sign-updates.sh v0.4.0 --run 46388813227` 先 `--no-upload` 演练再上传，
  三个安装包和 CI 日志的 SHA256 对上、四个签名核对过、SHA256SUMS.txt 和本机逐个核对过。发布说明写了 macOS 11 上装着 0.3.0 的先别更新（最低系统改成 12）。
  测试和修复见上面「0.4.0 发版前的测试和修复」，过程记在维护者本机 `work/release-0.4.0/PLAN.md`。候选分支 `rc/0.4.0` 用完删了。
  发布后 Devin 三台从 0.3.0 真的走了一次应用内更新到 0.4.0（Windows NSIS、Linux AppImage、macOS）：都过；在下的任务接着下（Windows、macOS 测到）、插件跟着换（Windows、macOS 自己跟上，Linux 手动点了刷新，见上面「待查」）。
- 2026-12-03 发布了 v0.5.0（GitHub 记 2026-12-02T18:21:56Z）：https://github.com/sol1560/Captae/releases/tag/v0.5.0 （标签指向 9bea488；dmg、Windows 安装程序、deb、AppImage，四个平台的更新包和 `.sig`、`latest.json`，
  4 个 GPL 源码包（附带程序版本没变，沿用 0.4.0 的）、SHA256SUMS.txt，共 15 个文件）。macOS 包用 9bea488 本机打的（公证 0 条提醒、check-bundle 全过），
  Windows / Linux 是 release-winlinux.yml 46934268723 按标签打的（检查都过，Windows 两条提醒是没签名）；`release-sign-updates.sh v0.5.0 --run 46934268723` 先 `--no-upload` 演练再上传，
  三个安装包和 CI 日志的 SHA256 对上、四个签名核对过、SHA256SUMS.txt 和本机 14 个文件逐个核对过。合进了 PR #7、#9；issue #8 推送合并时没被「Closes #8」自动关，留给维护者决定。
  测试和修复见上面「0.5.0 发版前的测试和修复」，过程记在维护者本机 `work/release-0.5.0/PLAN.md`。候选分支 `rc/0.5.0`、`test/sdown-b1-b7` 用完删了。
  发布后 Devin 三台从 0.4.0 真的走了一次应用内更新到 0.5.0（证据在 `work/release-0.5.0/devin/ev-update-*`）：自己查到新版、后台下好、「重新打开」装上、「已更新到 0.5.0」只弹一次、关于页 0.5.0，三台都过；
  Windows 安装程序静默装完，没有文件占用。更新时在下的任务接着下：Windows（16% 时更新，没点继续就接着下完）、macOS（41%）测到，Linux 那次更新前就快下完了，没测到（Linux 重开接着下在发版前测过）。
  插件跟着换：Windows 约 2 分钟扩展页就是 0.5.0；macOS、Linux 那两台 Chrome 加不上解压的插件（Linux 连最小的测试插件都加不上），只核到插件文件换成了 0.5.0。
  看到但不改的小地方（以前就这样）：`captae --version` 不认（`captae help` 第一行是版本）；超过 1 GiB 的直链下载中总大小按 aria2 的读数算，aria2 只给一位小数（1.1GiB），比真实大小少几个百分点，下完写真实大小。
- 2026-12-26 发布了 v1.0.0，2026-12-27 原地换过一次：https://github.com/sol1560/Captae/releases/tag/v1.0.0 （标签指向 4d17ab8；dmg、Windows 安装程序、deb、AppImage，四个平台的更新包和 `.sig`、`latest.json`，
  9 个源码包、SHA256SUMS.txt，共 20 个文件；服务器镜像 `ghcr.io/sol1560/captae-server`）。打包、测试、为什么换过，见上面「发布第一段」「发布第二段和覆盖」，过程记在维护者本机 `work/release-1.0/PLAN.md`。
- 2026-12-29 发布了 v1.1.0（16:26:42Z）：https://github.com/sol1560/Captae/releases/tag/v1.1.0 （标签指向 ed42a8f；两个 dmg、Windows 安装程序、deb、AppImage，五个平台的更新包和 `.sig`、`latest.json`，
  9 个源码包（附带程序版本没变，沿用 1.0.0 的）、SHA256SUMS.txt，共 23 个文件；服务器镜像 `1.1.0`、`latest`、`1.1.0-full`、`full`，`server-image.yml` 52556317640，这次没有拉下来起过）。
  Apple 芯片的包在维护者的 Mac 上打，Intel 的取 `release-winlinux.yml` 52460404542 编的回来签名，四个公证都是 Accepted、0 条提醒；Windows 是 52556290998，Linux 是 52556304588，都从标签打。
  `release-sign-updates.sh v1.1.0` 先 `--no-upload` 演练再上传。草稿上的 Windows 安装程序又自动取消了 20 次 M3U8，没有退出、没有残留。
  发布后在 GitHub 的干净机器上从公开的 1.0.0 应用内更新到公开的 1.1.0（52563784650）：Windows 两种（重新打开、退出时装）、AppImage 两种、deb、macOS 两种都过，下到一半的任务更新后接着下完（Windows、AppImage、deb 测了，macOS 没测）；
  Intel 包全新装过了；Release 上的文件按公开地址下载，校验值都对。实测脚本是 1.0.0 那次的，改了版本号和说明条数，在提交 27cd2c6 的 `.github/e2e-tmp/up/`。
  云端的 Claude 会话推不了标签、建不了 Release，这几步在维护者的 Mac 上用 `gh` 做。
- 1.0 起在本地分支 `release-1.0` 上开发，它和公开仓库的 `main` 是同一个提交，推送用 `git push origin release-1.0:main`（`public-main`、`rc/1.0`、`apple-music` 都是 1.0 以前的，不再用）。旧历史在本地 `round3` 等分支和远端 `archive`（`Captae-archive`），不要推到公开仓库。
- 发新版（1.0 多出来的步骤和先后见「1.0 发版的顺序」）：先写这一版的更新说明 `apps/desktop/release-notes/<版本>.json`（8 种语言，应用里更新前后都显示它，发版脚本没有它就停）→ 改四处版本号 → macOS 用 `scripts/build-release.sh`（也打出应用内更新用的 `.app.tar.gz` 和签名）→ 推标签、建草稿 Release 传 dmg 和源码包 → 手动运行 `release-winlinux.yml`（填标签、勾上传）
  → `scripts/release-macos-intel.sh <标签>`（取 Intel 版回来签名、公证，打好的 `_x64.dmg` 也传到草稿上）→ `scripts/release-sign-updates.sh <标签>`（签 Windows / Linux 的更新签名、生成 `latest.json`、补 `SHA256SUMS.txt`，见 DESIGN 15.6）→ 发布。点「发布」那一刻，装着 0.3.0 以后版本的用户就会收到更新。

## 应用内更新（2026-11-28，0.3.0 起）

- Captae 能在应用里更新自己（macOS、Windows、Linux 的 deb 和 AppImage）：Tauri 官方更新插件，更新地址是 GitHub 上最新 Release 的 `latest.json`，minisign 签名，
  签名里带版本号。做法、界面、发版、测试见 `docs/DESIGN.md` 第 15 节，计划和实测记录在维护者本机 `work/updater/`。
- 跟着做的：tauri 升到 2.12（插件要求）；浏览器插件和宿主跟着 Captae 换版本；AppImage 的插件文件夹拷到数据目录；自带的 yt-dlp 比自动更新装的新时用自带的。
- 签名私钥 `keys/updater.key`（`keys/` 不进仓库），密码在维护者的钥匙串里（服务名「Captae updater signing key」）。**私钥丢了，已经装上的 Captae 再也收不到更新**，要另外备份。
- 0.2.0 没有这个功能：0.2.0 的用户要手动下载一次 0.3.0（README 写明）。
- Devin 三台真机实测（2026-11-28）查出、修了的：Windows 安装钩子一个进程都没结束（安装程序是 32 位的，32 位 PowerShell 读不到 64 位进程的路径），浏览器拉起的插件宿主占着 captae.exe，
  更新装不上；captae.exe 文件属性里没有版本号；点「重新打开」时在下的任务新版里没接着下（Windows 被记成失败，各平台的任务号重新打开后对不上）；
  macOS 更新后新窗口不到前台；deb 在密码框点取消照样装上；AppImage 随带的系统库清单没跟着 Tauri 2.12 重新生成。做法见 DESIGN 14.7、15.2，记录在 `work/updater/PROGRESS.md`。

## 许可证和商业模式（已定）

- Captae 自己的代码用 AGPL-3.0-or-later，见 `LICENSE`（2026-11-26 从 MIT 改过来）。路线图：GitHub 上达到 5000 个 star 开始逐步切换到 MIT，达到 1 万个开始切换到 Unlicense；
  这是长期投入，要重写很多底层的东西（从 GPL / AGPL 项目拿来的只能重写；外部贡献者提 PR 前要先同意 `CONTRIBUTING.md` 里的贡献者协议，允许以后改用更宽松的开源许可证），做法见 `docs/LICENSING.md`「许可证路线图」。界面只用开源的部分：affectUI 免费组件（MIT）、HeroUI 开源版（用到时再加）、Sonner、React Bits 和 BoardUI 的免费部分；付费库只参考，代码不进仓库。
  课程（《Animations on the Web》）只用数值，练习和演示代码不进仓库。
- yt-dlp、ffmpeg、aria2 都只作为子进程调用，GPL 不会传染到 Captae 自己的代码上；安装包里附带它们的二进制，所以附上许可证原文和源码获取方式（`licenses/`、`THIRD_PARTY_NOTICES.md`）。
- 插件没有复制猫抓（cat-catch，GPL-3.0）的代码，以后也不拷（拷进来那一块就换不成 MIT）。cobalt 的代码和名字都没有用。
- 2026-09-26 定的：开源，完全免费，只挂打赏（Buy Me a Coffee 之类）。依据和引用在 `docs/LICENSING.md`。
