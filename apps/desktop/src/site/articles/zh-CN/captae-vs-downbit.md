---
title: Captae 和 Downbit 对比：功能、价格和区别
description: Captae 免费开源，只下一段、订阅频道、录直播、命令行和 MCP 都不收费；去掉赞助片段也免费。Downbit 安装包更小，能按 Plex 的目录存。逐项对比两款视频下载器。
slug: captae-vs-downbit
date: 2026-12-30
updated: 2026-12-31
faq:
  - q: Downbit 免费吗？
    a: 有免费版，没有时间限制，存 MP4 和 M4A，同时下载 2 个。只下一段、跳过赞助片段、订阅频道、录直播等功能在 Pro 里，19 美元一次买断，可在 3 台电脑上用。
  - q: Captae 能代替 Downbit Pro 吗？
    a: 只下一段、订阅频道、录直播、MP3 和 FLAC、去掉赞助片段、自定义文件名、命令行、MCP 这些 Captae 都免费提供。按 Plex、Jellyfin 的目录结构存，Captae 还没有。
  - q: Captae 和 Downbit 用的是同一个下载引擎吗？
    a: 不是。Captae 用 yt-dlp、FFmpeg、aria2，加上自己写的几个网站解析。Downbit 的引擎是用 Go 从头写的，不带 yt-dlp。
---

Captae 是我们做的，看这篇的时候请记着这一点。Downbit 的信息来自它的官网和文档，查证日期是 2026 年 12 月 30 日，版本是 0.2.19；Captae 是 1.2.0。

两款都有 macOS、Windows 和 Linux 版，粘链接就能下。最大的区别在两处：Downbit 把不少功能放进 19 美元的 Pro，Captae 全部免费并且开源；Downbit 专心做下载，Captae 还管下载以后的查找、剪辑和字幕。

## 逐项对比

| | Captae 1.2.0 | Downbit 0.2.19 |
|---|---|---|
| 价格 | 免费 | 免费版；Pro 19 美元一次买断，3 台电脑 |
| 源代码 | 公开，AGPL-3.0 | 没有公开 |
| 只下一段 | 免费，可选精确到帧 | Pro，从关键帧开始 |
| 录直播 | 免费 | Pro |
| 订阅频道 | 免费，每 6 小时查一次 | Pro，默认每小时查一次 |
| 去掉赞助片段 | 免费，只限 YouTube，默认关着 | Pro，只限 YouTube |
| MP3、FLAC、WAV、MKV | 免费 | Pro |
| 命令行下载 | 免费 | Pro |
| MCP（给 AI 助手用） | 免费 | 用它下载要 Pro |
| 同时下载 | 最多 6 个 | 免费版 2 个，Pro 最多 8 个 |
| 自定义文件名 | 免费 | Pro |
| Plex、Jellyfin 目录 | 没有 | Pro |
| 从浏览器下载 | 插件，按钮在网页里 | 书签按钮，加内置浏览器 |
| 搜字幕里的话 | 有 | 文档里没有提到 |
| 语音转文字 | 有，在本机运行 | 文档里没有提到 |
| 剪辑、拼接、烧录字幕 | 有 | 只提到截取一段和转 GIF |
| 放到自己的服务器上 | 有，Docker | 文档里没有提到 |
| ARM 版 Windows、Linux | 没有桌面安装包 | 有 |
| 安装包大小 | 163 到 370 MB | 约 7 到 11 MB |

## 选 Captae 的理由

大家最常问的只下一段、订阅频道和录直播，在 Captae 里不用付钱。源代码公开，你可以自己看它把登录状态存在哪、发了什么请求。

更大的差别在下载以后。素材库能按字幕里的话找视频，点一句就从那一秒播放。没有字幕就在本机识别一份，可以做成双语字幕放进视频。标几段、删几句就能导出一条新片子，原文件不动。这些事用 Downbit 下完，还得再开别的软件。

## 选 Downbit 的理由

它很小，安装包十来兆，Captae 要大得多。内置浏览器带广告拦截，登录一次以后所有下载都能用。它还有 ARM 版的 Windows 和 Linux 安装包。

如果视频要直接进 Plex、Jellyfin，那 Downbit Pro 更合适，它能按媒体服务器的目录结构存。

## 换过来麻烦吗

不麻烦。把 Downbit 下好的文件夹直接拖进 Captae，文件留在原来的位置，素材库里就能搜到。两个应用同时装着也不冲突，可以各用一周再决定。

想看更多选择，见 [9 款视频下载器对比](/zh-cn/compare/best-video-downloaders/)。

## 出处

- Downbit：[价格](https://downbit.app/zh/pricing)、[格式和赞助片段](https://downbit.app/docs/formats)、[订阅](https://downbit.app/docs/subscriptions)、[命令行和 MCP](https://downbit.app/docs/cli)、[浏览器书签](https://downbit.app/docs/extension)、[下载页](https://downbit.app/download)
- Captae：[功能说明](https://github.com/sol1560/Captae)、[安装包](https://github.com/sol1560/Captae/releases/latest)
