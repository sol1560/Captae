# 安全问题怎么报告 · Security Policy

[English](#english)

## 私下报告

发现了安全问题，请不要开公开的 issue，也不要在讨论区、社交媒体上先说。用 GitHub 的私下报告功能：

1. 打开 <https://github.com/sol1560/Captae/security/advisories/new>（仓库的 Security 页 › Report a vulnerability）。
2. 写清楚：哪个版本、哪个系统；怎么复现（最好有最小的步骤或脚本）；你认为能造成什么后果。

报告只有维护者看得到。维护者会在这条报告里回复；修好、发了新版以后再公开细节，愿意的话会在发布说明里写上你的名字。

不确定算不算安全问题也可以这样报，不算的话会请你改开普通的 issue。

## 支持哪些版本

只修最新的正式版。旧版本不单独出补丁，请先更新到最新版再确认问题还在不在（设置 › 关于里看版本，桌面端的应用内更新默认开着）。
自己部署的服务器（1.0 起）不会自己换镜像：照 `docs/DEPLOY.md` 第 9 节拉新镜像以后再确认。手机 App 的版本在它的「设置 › 关于」里。

| 版本 | 修不修 |
|---|---|
| 最新的正式版 | 修 |
| 更早的版本 | 不修，请更新 |

随安装包和服务器镜像附带的 yt-dlp、FFmpeg、aria2、deno、mpv（libmpv）、ONNX Runtime、Litestream，镜像里的 Debian 基础系统和 Python 包，是各自项目的东西（清单在 `THIRD_PARTY_NOTICES.md`）。
它们自己的漏洞请报给各自的项目；Captae 调用它们的方式有问题（参数、路径、传给它们的地址），或者 Captae 带的版本太旧、已经有公开的修复，算 Captae 的，报到这里。

## 哪些算、哪些不算

算的例子：

- 网页（包括嵌在别的网站里的广告、框架）不经用户操作，就能让 Captae 或浏览器插件去读这台电脑上、内网里的地址，或者带着用户的登录状态去请求别的网站；
- 远端服务器给的内容（文件名、播放列表、字幕、网页标题）能让 Captae 运行程序、写到保存位置以外、读到不该读的文件，或者把内存、磁盘撑爆；
- AI 助手（MCP）能做用户在设置里没有允许的事；
- 自己部署的网页版（1.0 起）：不登录能拿到数据、能绕过认证、能让服务器去读内网和云平台的元数据地址；
- 配对过的手机、连着的浏览器插件拿着自己的令牌，做到了它那一类令牌不该做的事（改设置、删素材、读各网站的登录状态）；
- 登录状态（cookies）、代理密码、密钥出现在日志、任务记录、报错原文或者发给别人的请求里。

不算的：

- 要先在这台电脑上有同一个用户的权限才能做到的事（能改 Captae 的设置文件的人，本来就能做任何事）；
- 用户自己在桌面端粘贴、确认下载的内网地址（桌面端默认允许，有人用它下自己 NAS 上的文件；服务器模式默认不允许）；
- 网站改版导致下载不了、下载到的内容不对（这是普通的 bug，开 issue）；
- 某个网站的服务条款、版权问题。

## 发版前的检查

- 每次推送和 PR：`cargo deny`（依赖里已知的漏洞、许可证）、`npm audit`、macOS 和 Ubuntu 上的测试（`.github/workflows/ci.yml`）。
- 每次发版前：对上一版以来的改动做一次安全扫描；大版本的候选版上对整个仓库再扫一次。扫出来的问题修完才发，摘要写进发布说明。
- 2026-10 对整个仓库的一次扫描出了 14 条（0 条严重、0 条高危、5 条中危、9 条低危），都已经处理：修掉了，或者出问题的旧界面和功能已经删除。
- 2026-12 在 1.0 候选版上对整个仓库又扫了一次，出了 27 条（0 条严重、0 条高危、8 条中危、19 条低危）。23 条在 1.0 里修掉了：借下载引擎的跳转去读内网、网站给的内容把内存撑爆、
  同名的文件被误删、自己部署的服务器的登录和文件权限、浏览器插件和复刻的网站之间的隔离。另外 4 条只和手机配对、手机 App 有关：1.0 不带这个功能，随手机 App 一起修。

自己部署的服务器防什么、不防什么、部署的人要自己做什么，写在 `docs/DEPLOY.md` 第 12 节。

---

<a id="english"></a>

## Reporting privately

If you find a security problem, please don't open a public issue or post about it first. Use GitHub's private vulnerability reporting:

1. Go to <https://github.com/sol1560/Captae/security/advisories/new> (the repository's Security tab › Report a vulnerability).
2. Include the version and operating system, how to reproduce it (minimal steps or a script are best), and what you think the impact is.

Only the maintainer can see the report. You'll get a reply in that report. Details are published after a fixed version is out, and you'll be credited in the release notes if you'd like.

If you aren't sure whether something is a security problem, report it the same way. If it isn't, you'll be asked to open a regular issue.

## Supported versions

Only the latest release gets fixes. Older versions don't get separate patches, so please update first and check whether the problem is still there (the version is under Settings › About, and the desktop app's in-app updates are on by default).
A self-hosted server (from 1.0) doesn't replace its own image: pull the new image as described in section 9 of `docs/DEPLOY.en.md`, then check again. The phone apps show their version under Settings › About.

| Version | Fixed |
|---|---|
| Latest release | Yes |
| Anything older | No, please update |

yt-dlp, FFmpeg, aria2, deno, mpv (libmpv), ONNX Runtime and Litestream, plus the Debian base system and Python packages in the server image, ship with Captae but belong to their own projects (the list is in `THIRD_PARTY_NOTICES.md`).
Report their own vulnerabilities to those projects. Problems in how Captae calls them (arguments, paths, the addresses it hands them), or Captae shipping a version that is too old when a public fix already exists, belong here.

## In scope and out of scope

In scope, for example:

- A web page (including ads and frames embedded in other sites) that, with no user action, makes Captae or the browser extension read addresses on this computer or the local network, or send requests to other sites with the user's login state;
- Content from a remote server (file names, playlists, subtitles, page titles) that makes Captae run a program, write outside the save location, read files it shouldn't, or exhaust memory or disk;
- An AI assistant (MCP) doing something the user hasn't allowed in Settings;
- The self-hosted web version (from 1.0): getting data without signing in, bypassing authentication, or making the server read private-network or cloud metadata addresses;
- A paired phone or a connected browser extension using its own token to do something that kind of token shouldn't be able to do (change settings, delete items, read site sign-ins);
- Login state (cookies), proxy passwords or keys showing up in logs, task records, raw error text or requests sent to others.

Out of scope:

- Anything that first needs the same user's access on this computer (someone who can edit Captae's settings file can already do anything);
- Private-network addresses the user pastes and confirms in the desktop app (the desktop app allows them by default, because people use it to download from their own NAS; server mode blocks them by default);
- Downloads that fail or come out wrong because a site changed (a regular bug, please open an issue);
- A site's terms of service or copyright questions.

## Checks before a release

- On every push and pull request: `cargo deny` (known vulnerabilities and licenses in dependencies), `npm audit`, and tests on macOS and Ubuntu (`.github/workflows/ci.yml`).
- Before every release: a security scan of the changes since the previous release, plus a whole-repository scan on release candidates of major versions. Findings are fixed before the release and summarized in the release notes.
- A whole-repository scan in October 2026 produced 14 findings (0 critical, 0 high, 5 medium, 9 low). All of them have been dealt with: fixed, or the old UI and feature they were in has been removed.
- A second whole-repository scan, on the 1.0 release candidate in December 2026, produced 27 findings (0 critical, 0 high, 8 medium, 19 low). 23 are fixed in 1.0: reaching the local network through redirects in the download engine, content from sites exhausting memory,
  same-named files being deleted by mistake, sign-in and file permissions on self-hosted servers, and isolation between the browser extension and cloned sites. The other 4 only concern phone pairing and the phone apps: 1.0 doesn't include that feature, and they will be fixed with the phone apps.

What a self-hosted server defends against, what it doesn't, and what the person deploying it has to do are in section 12 of `docs/DEPLOY.en.md`.
