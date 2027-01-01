# Captae · 给 AI 助手的项目说明

先看 `HANDOFF.md`（交接文档）和 `docs/DESIGN.md`（设计和架构）。改界面前看 `docs/design/README.md`（视觉规范），加或改动效前看 `docs/MOTION.md`（动效规范），
加或改给人看的文字前看 `docs/I18N.md`（多语言的写法：代码里写中文原文，用 `t()` / `tr!` / `tr()` 包起来）。

## 测试和运行的规矩

- 开发版桌面端要换标识编译（`TAURI_CONFIG='{"identifier":"app.captae.dev"}' cargo build -p captae-desktop`），并且一定设 `CAPTAE_HOME=<测试目录>` 再运行，
  不然会被交给正在用的 Captae、读写正式的数据、改浏览器里插件宿主的登记。原因和调试开关见 `docs/DESIGN.md` 第 11 节。
- 测试数据目录的 `data/settings.json` 写 `"autoUpdate": false`；测「发给 AI」时设 `CAPTAE_TEST_NO_CLIPBOARD=1`，不要动系统剪贴板。
- 改了界面跑 `npx tsc --noEmit -p .` 和演示构建；改了插件工具栏面板要 `npm run build:popup`（产物 `extension/popup/` 提交进仓库）。
- 改了网页版的事件连接（`apps/desktop/src/web/events.ts`、`link.ts`）跑 `node --test apps/desktop/src/web/events.test.mjs`；
  改了长命令被代理掐断以后等结果的那一段（`apps/desktop/src/web/longcall.ts`、`web/bridge.ts`）跑 `node --test apps/desktop/src/web/longcall.test.mjs`；
  改了重连以后对后台任务的那一段（`apps/desktop/src/lib/reconcile.ts`）跑 `node --test apps/desktop/src/lib/reconcile.test.mjs`（`docs/DESIGN.md` 9.3）。
- 改了按字幕剪的规则（核心库 `edl.rs` 或界面的 `pages/library/player/edl.ts`，两边要一样，`docs/DESIGN.md` 6.2）：两边一起改，例子 `crates/captae-core/src/edl_cases.json` 一起改，
  跑 `cargo test -p captae-core edl` 和 `node --test apps/desktop/src/pages/library/player/edl.test.mjs`。
- 改了自定义文件名的规则（核心库 `naming.rs` 和界面 `apps/desktop/src/lib/fileName.ts`，两边要一样，`docs/DESIGN.md` 4.1）：两边一起改，例子 `crates/captae-core/src/naming_cases.json` 一起改，
  跑 `cargo test -p captae-core naming` 和 `node --test apps/desktop/src/lib/fileName.test.mjs`。
- 改了挑清晰度的规则（`pick.rs`、`ytdlp::format_selector`、`MP4_SORT`）或清理、截短文件名的规则（`util.rs`）、M3U8 的算术（`playlist.rs`）、任务状态的规则（`flow.rs`）：跑 `cargo kani -p captae-core --no-default-features`（安装和每条管到哪见 `docs/DESIGN.md` 11.1）；
  表达式、排序变了，或者换了附带的 yt-dlp，先用 `scripts/format-cases.py` 重新生成 `format_cases.json`。
- 改了插件的站点模块（`extension/lib/sites/`）、字幕语言代码（`extension/lib/subs.js`），或者设置消息、去向、连服务器的状态（`extension/lib/settings.js`、`server.js`、`vault.js`）
  跑 `node --test scripts/test-extension.mjs`；插件的 js 都过一遍 `node --check`。
- 改了给人看的文字跑 `python3 scripts/i18n.py check`（英文词表必须齐）；发版前跑 `python3 scripts/i18n.py check --strict`（8 种语言都要齐）。
- README 有三份：首页 `README.md`（左边英文、右边中文，放简介、下载和各节的链接，也保留许可证、赞助和友情链接；赞助的中英全文和两份说明里的一样，一起改），完整说明 `README.zh-CN.md`（中文）和 `README.en.md`（英文）。
  完整说明改一份就同步改另一份，行数保持一样（界面上的名字照 `docs/I18N.md` 第 8 节的术语表）；首页链接着两份里的小标题，改了小标题要一起改首页的链接。首页两栏的意思要一样，写短一点。
  部署文档 `docs/DEPLOY.md`、`docs/DEPLOY.en.md` 也是两份一起改，行数保持一样；界面里的链接指着文档里的锚点（`<a id="…">`），锚点的名字不要动。
- 官网（`apps/desktop/src/site/`）的页面、对比文章的写法、构建和部署看 `docs/SITE.md`；改了 `src/site/` 或 `vite.site.*` 跑 `npm run build:site`。
- Windows / Linux（`docs/DESIGN.md` 第 14 节）：改了 Rust 要过 `cargo check --target x86_64-pc-windows-gnu -p captae-core -p captae-cli -p captae-desktop --tests`（只查编译），再去掉 `--tests` 查一遍（只写在 dev-dependencies 里的包，带 `--tests` 和 `cargo test` 都查不出来，打正式包才报），和 Docker 里 Ubuntu 22.04 的 `cargo test`；
  真窗口、安装包、插件宿主这些只在真系统上看得出的，在 Devin 的 Windows / Linux 虚拟机上测，不在这台 Mac 上起测试版。打包：`scripts/build-release-windows.ps1`（Windows 上）、`scripts/build-release-linux.sh`（Ubuntu 22.04 上）。
- 应用内更新（`docs/DESIGN.md` 第 15 节）：签名私钥 `keys/updater.key`（密码在维护者的钥匙串里），只在维护者的 Mac 上签，不要放进 CI。
  实测更新时把更新地址换成本机测试服务（`work/updater/tools/build-test.sh` 的做法），测试版照样一定设 `CAPTAE_HOME`；不要让测试版用正式的更新地址。
- 依赖变了跑 `python3 scripts/gen-licenses.py` 更新 `licenses/`（要在装了 Android 依赖的那个工作区里跑，别的工作区里 `licenses/android-libraries.md` 会少一行）和 `cargo deny check`（配置在 `deny.toml`）；
  新加自己的 crate 时，`deny.toml` 的许可那一段和 `gen-licenses.py` 的 `OWN` 名单各加一行。打包用 `scripts/build-release.sh`（编译时去掉本机路径，最后自动运行 `scripts/check-bundle.sh`）。
- 看测试结果：把整份输出写进日志文件，筛 `^test result` 并单独数 `FAILED`，不要用会截断输出的管道（1.0 合并时这样漏看过一条失败）。
- 后端的命令（`docs/DESIGN.md` 第 16 节）：逻辑写在核心库的 `crates/captae-core/src/ops/`，桌面端的 Tauri 命令只是封装；加了、删了命令要登记进 `crates/captae-api/src/table.rs` 的权限表
  （进接口的和不进接口的加起来要等于桌面端全部命令，测试会数），跑 `cargo test -p captae-api`。
- 改了服务器程序、后端接口或它们用到的核心库（`crates/captae-server`、`crates/captae-api`，`docs/DESIGN.md` 第 17 节）跑 `cargo test -p captae-api -p captae-server`
  （`tests/resume.rs` 要本机有 ffprobe 和 1.37 以上的 aria2c，没有就跳过，跳过不算过）；改了网页版的界面（`apps/desktop/src/web/`，或者桌面端和网页版共用的页面）跑 `npm run build:web`。
  要动镜像或者动到登录、文件、上传这些只有整条链路才看得出的：`deploy/docker/build.sh --platforms linux/arm64 --variants default` 构建以后在容器里走端到端
  （认领、通行密钥、下载、播放、重启后数据还在；脚本在维护者本机 `work/1.0/p3/`，`docs/DESIGN.md` 17.8）。测试用的容器、卷、网络用完删掉。
- 改了插件连服务器的部分（`extension/lib/server.js`、服务器的 `ext.rs`）跑 `node --test scripts/test-extension.mjs` 和 `cargo test -p captae-server`：配对码的算法两边各一份、用同一组例子，要一起改。
- 搜画面（`crates/captae-core/src/vision/`，`docs/DESIGN.md` 6.3）：要真模型的测试没设 `CAPTAE_TEST_VISION_MODELS=<模型目录>` 时是悄悄跳过的；验收时再设 `CAPTAE_TEST_VISION_REQUIRE=1`，找不到模型就直接失败。
- 手机端（`apps/ios`、`apps/android`、`crates/captae-mobile`、`crates/captae-remote`，`docs/DESIGN.md` 第 18 节）：改了 Rust 跑 `cargo test -p captae-mobile -p captae-remote`，
  再重编两边：`scripts/mobile/build-rust-ios.sh`、`scripts/mobile/build-rust-android.sh`，Android 在 `apps/android` 里 `./gradlew :app:assembleDebug :app:assembleRelease :app:testDebugUnitTest`，
  iOS 在 `apps/ios` 里 `xcodegen generate` 以后用 `xcodebuild` 编 Debug 和 Release（只动了核心库、没动手机端代码时也要重编一遍，绑定是一起生成的）。
  改了 iOS 上给人看的文字跑 `python3 apps/ios/scripts/check-strings.py`（先 `apps/ios/scripts/sync-strings.sh`）；改了笔画识别跑 `apps/ios/scripts/test-ink.sh`；
  改了 iOS 存到手机的起名、扫码页的再认规矩（`Model/SaveName.swift`、`Pairing/ScanGate.swift`）跑 `apps/ios/scripts/test-logic.sh`；
  iOS 归档以后跑 `python3 apps/ios/scripts/check-privacy.py <归档里的 Captae.app>`（隐私清单和实际用到的接口对不对得上）。Android 的 release 开着 R8：加了 JNI 入口、反射用法要补 `app/proguard-rules.pro`，装 release 包把主路走一遍。
- 改了 iOS 快捷指令（`apps/shortcuts/build.py`）：跑 `python3 apps/shortcuts/build.py` 和 `python3 apps/shortcuts/test.py`，再在登录了 iCloud 的 Mac 上跑 `apps/shortcuts/sign.sh`，`unsigned/` 和 `dist/` 一起提交；
  改了插件连服务器的接口或配对码的算法，快捷指令也要跟着改。
- 版本号：手机 App、服务器镜像都只读仓库根 `Cargo.toml` 的 `[workspace.package] version`（`scripts/mobile/version.sh`、`deploy/docker/build.sh`），不要在别处另写；
  桌面端另有三处要跟着改（`apps/desktop/src-tauri/tauri.conf.json`、`apps/desktop/package.json`、`extension/manifest.json`），发版以外的时候都不要动。
- 要上外面的平台测试（Railway、Cloudflare 这类按用量计费的）：先问用户；部署之前先把删除写成脚本、在本机起一个到点自己删的后台保险，测完当场删、列一遍核对，不靠自己记得。

## UI 库

<!-- 选型由用户决定；加库或换库先问用户。规则见 ~/.agents/skills/ui-libraries -->
Captae 开源（AGPL-3.0-or-later，许可证路线图见 `docs/LICENSING.md`），只用各库免费开源的部分。付费部分（affectUI Pro、HeroUI Pro、React Bits Pro、BoardUI Pro）只参考，代码不进仓库。
- affectUI 免费组件（MIT）：主力。按钮、菜单、弹窗、表单、分段控件、提示等
- HeroUI 开源版（`@heroui/react`，MIT）：affectUI 免费项里没有的基础件，用到时再加
- Sonner（MIT）：toast
- React Bits、BoardUI：只用开源免费的部分，用之前核对许可证
- 2026-11-23 用户选定（「都可以用，只要是开源的」）
- 手机端（`apps/ios`、`apps/android`，2026-11-24 用户选定原生 SwiftUI + Compose）：上面的 React 库用不上。iOS 只用系统控件和系统 Liquid Glass（`.glassEffect`、`.buttonStyle(.glass)`），
  不拼假玻璃；Android 用 backdrop（`io.github.kyant0:backdrop`，Apache-2.0）上自己写的玻璃组件，不用 Material 3 组件。计划在 `work/mobile/PLAN.md`
