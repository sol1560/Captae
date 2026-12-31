# Captae

<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>
<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily?language=Rust" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>

<table>
<tr>
<td width="50%" valign="top">

### English

Save videos, audio and images from the web to your own computer. Paste a link, or click “Download” next to a video in your browser: Captae picks the quality, downloads it and adds it to a library you can search.

**[Download](#download)** · **[Full guide](README.en.md)**

</td>
<td width="50%" valign="top">

### 简体中文

把网上的视频、声音和图片存到你自己的电脑上。粘贴一个链接，或者在浏览器里点视频旁边的「下载」，Captae 挑好清晰度、下载、放进能搜索的素材库。

**[下载安装](#download)** · **[完整说明](README.zh-CN.md)**

</td>
</tr>
<tr>
<td width="50%" valign="top">

![Downloads page in English](screenshots/downloads.en.png)

</td>
<td width="50%" valign="top">

![中文界面的下载页](screenshots/downloads.png)

</td>
</tr>
<tr>
<td width="50%" valign="top">

**Over a thousand sites**: YouTube, Bilibili, X, TikTok / Douyin, Instagram, Threads and more, plus M3U8 streams and direct links

**Sites that need sign-in**: sign in once in Captae, or use your browser's sign-in through the extension

**Live streams and parts**: record a live stream, or download only part of a video

**Searchable library**: find things by title, by what's said in the subtitles, or by what's in the picture

**Editing**: trim, combine, convert, turn speech into text, add bilingual subtitles

**Browser extension**: a download button right next to videos on the page

**AI assistants**: Claude, Cursor and others can use Captae through MCP

**Self-hosting**: run it on your own NAS or server and open it in a browser

Your files and sign-ins stay on your own computer, or on the server you run yourself. DRM-protected content can't be downloaded. Please only download what you have the right to.

</td>
<td width="50%" valign="top">

**上千个网站**：YouTube、B 站、X、抖音 / TikTok、Instagram、Threads 等，还有 M3U8 流和媒体直链

**要登录的也能下**：在 Captae 里登录一次，或者用浏览器插件带上浏览器里的登录状态

**录直播、只下一段**：正在直播的可以录下来，长视频可以只下其中一段

**能搜的素材库**：按标题、字幕里说的话、画面里有什么来找

**剪辑处理**：剪辑、拼接、转换格式、语音转文字、做双语字幕

**浏览器插件**：下载按钮直接出现在网页的视频旁边

**AI 助手**：Claude、Cursor 等可以通过 MCP 使用 Captae

**自己部署**：放在自己的 NAS 或服务器上，用浏览器打开

文件和登录状态只留在你自己的电脑上，或者你自己部署的服务器上。受 DRM 保护的内容不能下载。请只下载你有权下载的内容。

</td>
</tr>
</table>

<a id="download"></a>

## Download · 下载

**[Get the latest version · 下载最新版](https://github.com/sol1560/Captae/releases/latest)**

| System · 系统 | File to pick · 选哪个文件 | How to install · 安装步骤 |
|---|---|---|
| macOS 12.3+, Apple Silicon（M 系列芯片） | `_aarch64.dmg` | [English](README.en.md#install-macos-apple-silicon) · [中文](README.zh-CN.md#安装macosapple-silicon) |
| macOS 12.3+, Intel | `_x64.dmg` | [English](README.en.md#install-macos-apple-silicon) · [中文](README.zh-CN.md#安装macosapple-silicon) |
| Windows 10 / 11, x64 | `_x64-setup.exe` | [English](README.en.md#install-windows-10--11-x64) · [中文](README.zh-CN.md#安装windows-10--11x64) |
| Ubuntu 22.04+, Debian 12 | `_amd64.deb` | [English](README.en.md#install-linux-x86_64) · [中文](README.zh-CN.md#安装linuxx86_64) |
| Other Linux · 其他 Linux（x86_64） | `_amd64.AppImage` | [English](README.en.md#install-linux-x86_64) · [中文](README.zh-CN.md#安装linuxx86_64) |
| NAS, server · NAS、服务器 | Docker | [English](README.en.md#self-hosting-the-web-version) · [中文](README.zh-CN.md#自己部署网页版) |

## Guides · 说明

| Topic · 内容 | English | 中文 |
|---|---|---|
| Browser extension · 浏览器插件 | [Read](README.en.md#install-the-browser-extension) | [查看](README.zh-CN.md#装浏览器插件) |
| Signing in to sites · 登录网站 | [Read](README.en.md#signing-in-to-sites-that-need-it) | [查看](README.zh-CN.md#登录要登录的网站) |
| AI assistants · AI 助手 | [Read](README.en.md#connect-an-ai-assistant) | [查看](README.zh-CN.md#连接-ai-助手) |
| Bilingual subtitles · 双语字幕 | [Read](README.en.md#bilingual-subtitles) | [查看](README.zh-CN.md#双语字幕) |
| Supported sites and limits · 支持范围 | [Read](README.en.md#whats-supported) | [查看](README.zh-CN.md#支持范围) |
| Building from source · 开发 | [Read](README.en.md#development) | [查看](README.zh-CN.md#开发) |

The app itself comes in 8 languages and follows your system. · 界面有 8 种语言，默认跟随系统。

## License · 许可证

[AGPL-3.0-or-later](LICENSE). Details · 详细说明：[English](README.en.md#license) · [中文](README.zh-CN.md#许可证)

## Sponsor · 赞助

<a href="https://volae.net"><img src="docs/sponsors/volae.png" alt="Volae" height="64"></a>

Thanks to **[Volae](https://volae.net)** for sponsoring Captae.

Volae is a customer relationship and growth system for businesses that sell to companies or to individuals. Your customers are scattered across email, chat, social and outreach; Volae merges each person into one record
(where they came from, what they asked, what they bought, grouped by company for B2B) and hands it to an always-on Coworker that runs the missions you set to win and keep customers. Only the calls that need your judgment land in “Waiting for you”.

- **SEO and GEO**: asks ChatGPT, Perplexity, Gemini and other AI engines the questions real buyers ask, to see whether they mention you, what they say about you and whom they cite. When they get something wrong, it drafts the change to your site for your approval, then asks again after it ships to check that the answer changed.
- **Social**: finds discussions about you across 14 platforms, writes replies and rehearses them first, and posts only after you say yes.
- **B2B prospecting**: finds the right companies and local shops, shows you a few sample emails first, then sends first emails and follow-ups in the style you approved.
- **Customers**: answers your inbox, tracks customer health and writes check-in emails. Questions that keep coming up in support become topics for content and outreach.
- **Getting started**: paste your URL. Your Coworker reads your site, asks up to 4 quick questions, shares its take on your product, buyers and competitors, and drafts your first plan. No forms to fill in or accounts to connect first.
- Use it on the web or from your own Claude Code / Codex. Every plan has every feature and differs only in credits; start free with 200 credits when you add a card (adding a card doesn't charge it).

感谢 **[Volae](https://volae.net)** 赞助 Captae。

Volae 是客户关系和增长系统，卖给公司或个人的生意都能用。客户散在邮件、聊天、社媒和外联里，Volae 把每个人合成一份档案
（从哪来、问过什么、买过什么，卖给公司的按公司归在一起），再交给一个一直在线的「同事」，按你开的 mission 去拉新和管老客户，只有要你判断的才放进「等你」。

- **SEO 和 GEO**：拿买家真会问的问题去问 ChatGPT、Perplexity、Gemini 等 AI，看它们提不提你、怎么说你、引用了谁；说错了就写好官网的改动等你批，上线后再问一遍看改过来没有。
- **社媒运营**：在 14 个平台上找和你有关的讨论，写好回复、先预演一遍，你点头再发。
- **B2B 获客**：找对口的公司和本地商家，先写几封样信给你看，按你认可的写法发第一封和后面的跟进。
- **老客户**：回收件箱里的来信、看客户健康度、写回访信；来信里反复出现的问题会变成内容和外联的选题。
- **上手**：贴一个网址就行。同事读完你的网站，最多问 4 个问题，说出它对你的产品、买家和竞品的判断，给出第一份计划，不用先填表、连账号。
- 网页里能用，也能在自己的 Claude Code / Codex 里用。各档功能一样、只差额度；免费开始，绑卡送 200 额度（绑卡不扣钱）。

## Friends · 友情链接

- [LINUX DO](https://linux.do): a Chinese-language tech community · 中文技术社区

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date&theme=dark" />
  <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
  <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
</picture>
