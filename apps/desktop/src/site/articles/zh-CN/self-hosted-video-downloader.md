---
title: 自己部署的视频下载器对比：Captae、MeTube、Tube Archivist、Pinchflat
description: 在 NAS 或 VPS 上放一个视频下载器，选哪个？对比 Captae、MeTube、Tube Archivist 和 Pinchflat 的网站支持、订阅、媒体库、Plex 和 Jellyfin 支持和内存要求。
slug: self-hosted-video-downloader
date: 2026-12-30
updated: 2026-12-31
faq:
  - q: NAS 上装哪个视频下载器最省资源？
    a: Captae 的默认镜像 1 核、512 MB 内存就能下载和播放。Tube Archivist 官方说小规模约要 2 GB 内存，中大规模约 4 GB。MeTube 和 Pinchflat 都是单个容器，说明里没有写内存要求。
  - q: 想把 YouTube 频道自动放进 Plex 或 Jellyfin，用哪个？
    a: Pinchflat 最对口，它就是为媒体中心设计的。Tube Archivist 有 Plex 和 Jellyfin 插件。Captae 现在不会按媒体服务器的目录结构存文件。
  - q: 这几个都是开源的吗？
    a: 都是。Captae、MeTube 和 Pinchflat 用 AGPL-3.0，Tube Archivist 用 GPL-3.0。
---

把下载器放在一直开着的机器上，手机、平板和电脑都能用浏览器打开，视频也集中在一处。下面四款都开源、都能用 Docker 部署。Captae 是我们做的，其余信息来自各项目的仓库，查证日期是 2026 年 12 月 30 日。

## 对比

| | Captae | MeTube | Tube Archivist | Pinchflat |
|---|---|---|---|---|
| 主要用途 | 下载、查找、剪辑 | 粘链接就下 | 存档 YouTube 频道 | 自动下载频道给媒体中心 |
| 网站 | 上千个 | yt-dlp 支持的都行 | YouTube | YouTube |
| 订阅 | YouTube、B 站、播客 | 频道和播放列表 | YouTube 频道 | YouTube 频道和播放列表 |
| 在网页里播放 | 有 | 不管，下完为止 | 有，记得看没看过 | 不是为这个设计的 |
| 搜字幕 | 有 | 没有 | 有 | 介绍里没有提到 |
| 剪辑、转换、做字幕 | 有 | 没有 | 介绍里没有提到 | 介绍里没有提到 |
| SponsorBlock | 有，YouTube，默认关着 | 可以通过 yt-dlp 选项 | 有 | 有 |
| Plex、Jellyfin | 没有 | 自己写文件名模板 | 有插件 | 有，重点功能 |
| 登录保护 | 通行密钥或访问密码 | 要在反向代理上加 | 用户名和密码 | 可设用户名和密码 |
| 多用户 | 没有，只有一个主人 | 说明里没有提到 | 有只读用户 | 介绍里没有提到 |
| 许可证 | AGPL-3.0 | AGPL-3.0 | GPL-3.0 | AGPL-3.0 |

## Captae：下完还要用的人

Captae 的服务器版和桌面端是同一套界面，在浏览器里就能搜字幕、看视频、剪一段出来、转格式。桌面浏览器装上插件以后，在网页上点一下，可以选择让服务器去下。默认镜像 1 核、512 MB 内存就能跑，有 amd64 和 arm64 两种。

它也有明确的短板：只能一个人用，也不会按 Plex 的目录结构存。语音转文字和搜画面要换成 `full` 镜像，建议 2 GB 内存以上。我们还没有在真的群晖和威联通上测过。

## MeTube：最简单

一条 `docker run` 就能用，粘链接、选格式、下载，也能订阅频道。它明说自己只负责下载，文件写完就不管了。作者跟着 yt-dlp 的每个稳定版自动出新镜像。它自己不带登录，放在公网上要在前面加一层验证。

## Tube Archivist：认真存档 YouTube

它给 YouTube 视频建索引，频道、播放列表、字幕和评论都能存，还记得哪些看过了。代价是重一些，除了主程序还要跑 ElasticSearch 和 Redis，而且媒体文件的命名没法自己定。

## Pinchflat：配合 Plex、Jellyfin 和 Kodi

设好规则它就自己跑：新视频自动下载，按你定的规则命名，旧的可以自动删掉，也能生成播客 RSS。它只管 YouTube。仓库里最新的正式版是 2025 年 9 月的，装之前可以看一眼项目近况。

## 怎么选

下各种网站的视频，还要找片段和剪辑，用 Captae。只要一个粘链接的框，用 MeTube。收藏 YouTube 频道，用 Tube Archivist。视频要进 Plex 或 Jellyfin，用 Pinchflat。它们可以装在同一台机器上，端口错开就行。

Captae 的部署步骤在 [部署文档](https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.md) 里。只在电脑上用的话，看 [9 款视频下载器对比](/zh-cn/compare/best-video-downloaders/)。

## 出处

- [MeTube 仓库](https://github.com/alexta69/metube)、[订阅说明](https://github.com/alexta69/metube/wiki/Subscriptions)
- [Tube Archivist 仓库](https://github.com/tubearchivist/tubearchivist)
- [Pinchflat 仓库](https://github.com/kieraneglin/pinchflat)、[版本列表](https://github.com/kieraneglin/pinchflat/releases)
- [Captae 部署文档](https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.md)
