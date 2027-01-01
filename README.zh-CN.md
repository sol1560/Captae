# Captae

[首页](README.md) | 简体中文 | [English](README.en.md)

<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>
<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily?language=Rust" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>

macOS、Windows、Linux 上的本地媒体下载和管理工具。粘贴一个链接，或者在浏览器里点视频旁边的「下载」，Captae 挑好清晰度、下载、存成好用的文件，放进能搜字幕的素材库；
Claude、Cursor 这些 AI 助手也能通过 MCP 让它下载、找素材、转文字。所有文件、素材和登录状态都只在你自己的电脑上；1.0 起也可以部署在你自己的服务器上、用浏览器打开，那时它们在你自己的服务器上。开源，AGPL-3.0 许可。

![下载页](screenshots/downloads.png)

## 能做什么

- **下载**：YouTube、B 站、X、抖音 / TikTok、Instagram、Threads 等网站的视频和音频（大多数网页交给 yt-dlp，Threads 的帖子链接由 Captae 自己读），M3U8（HLS）流和媒体直链。
  下载前能看每一档清晰度多大，YouTube 这类网站还能自己挑清晰度、格式和编码（列出码率和大小）；播放列表、合集（B 站、抖音）、多视频帖子、B 站分 P 可以挑着下，正在下的视频属于某个合集时也能直接「下载整个合集」；可以只下视频里的一段（输入框的「+」›「只下一段…」）；YouTube 视频可以去掉赞助片段；正在直播的可以「从现在开始录」，录够了「停止并保存」。
- **要登录的也能下**：在 Captae 自带的登录窗口里登录一次，或者用浏览器插件带上浏览器里的登录状态（见下面「登录」）。
- **说清楚为什么下不了**：要登录、要验证、地区限制、被网络拦截、视频已删除、受 DRM 保护……每种都有对应的说法和下一步按钮，不是一句笼统的「失败」。
- **素材库**：下好的文件自动入库，按标题、标签、字幕里的话和画面搜（见下面「搜索」）；搜到字幕里的某句话时列出是哪一句、第几秒，点一下从那一秒开始播，也能剪出这一句、把几句拼成一段；转换格式（MP4、WebM、MOV、ProRes、MP3、FLAC……）、精确剪辑、拼接、换音轨、生成字幕、做成双语字幕放进视频（见下面「双语字幕」）、在访达中显示；重新编码时用显卡加速，显卡编不了自动换回普通编码。
  本机的视频、声音、图片（或者装着它们的文件夹）直接拖进窗口就放进素材库，文件留在原来的位置；「复制文件」以后能粘贴到访达或剪辑软件里。
  可以用你自己的 AI 模型（DeepSeek、OpenAI、本地的 Ollama……，自己填密钥）按内容分好类、加标签，分好的类能改名、合并，新下载的自动放进去；发过去的只有标题、简介和来源，看不出内容时附上封面和字幕的开头一段（最多 300 字）。
- **预览和剪辑**（1.0）：素材库里直接看，点「放大」占满整页；在时间轴上标出要留的几段，或者在逐句字幕里删掉几句，无损或精确导出，原文件不动（见下面「预览和剪辑」）。
- **搜画面**（1.0）：用一句话找画面，模型在你自己的电脑上运行，画面不上传（见下面「搜索」）。
- **加入 Apple Music**（1.0，macOS）：素材库里的歌和 MV 整理好加进「音乐」App：认出是哪首歌、补上歌名专辑封面、带上歌词，MV 前后多出来的片头片尾会剪掉（见下面「加入 Apple Music」）。
- **语音转文字**：没有字幕的视频在本机识别成字幕和文字稿（faster-whisper，声音不上传）。
- **发给 AI**：把一个视频整理成文字稿 + 关键画面，放进剪贴板，贴进 AI 对话就能让它理解视频内容。
- **复制了链接也能下**：复制了视频链接、1 分钟内打开 Captae，它在下载页问一句要不要下（复制的那一刻什么都不弹）；Captae 里也能直接粘贴。抖音、小红书、B 站这些 App「分享」复制出来的一段文字也认，只取里面的链接；一次粘几条链接，回车全部开始下载。在 macOS 和 Linux 上，从浏览器地址栏把链接拖进 Captae 也会开始下载（Windows 上请粘贴）。
- **订阅频道**：订阅 YouTube、B 站的频道和播放列表、播客的 RSS，Captae 开着时每 6 小时查一次，有新视频时侧栏「订阅」旁边写几个；可以只提醒，也可以查到就自动下载。粘频道、播放列表的链接时也能顺手订阅。
- **主播开播自动录**：订阅抖音、B 站的直播间，Captae 开着时每分钟看一次，开播了马上录，不用登录、不用守着；断了会接着录，下播了自己停，录好放进素材库。也可以只提醒，或者只存声音。电脑睡着、Captae 关着时录不了。
- **浏览器插件**：网页里的视频旁边出现下载按钮和清晰度菜单，右下角显示进度；工具栏面板列出这一页能下的视频、声音和图片，最近找到的也会出现在 Captae 的侧栏里。
  YouTube、X、小红书、B 站、TikTok、抖音、Instagram、Threads、Facebook 上，「下载」按钮直接放进网站自己的那一排按钮里（点赞、分享旁边），信息流里每条帖子下的就是这条帖子的视频；
  小红书图文、X、Threads 和 Instagram 的图片帖能直接下原图（Instagram 要在浏览器里登录，没登录时只有网页上显示的那几张，尺寸可能小一些）；Captae 里粘小红书图文笔记（要先在 Captae 里登录小红书）、抖音图集、Threads 帖子的链接也能下，实况图存成苹果的实况照片；有字幕的视频，菜单里能单独下字幕（SRT）。
  1.0 起插件还能连到你自己部署的 Captae 服务器，让服务器去下（见下面「自己部署网页版」）。
- **存网页**：在网页上点右键「把这个网页存下来」，或者插件面板里「存下 › 存成网页」，整个网页存成一个 .html，图片、字体、样式和视频当时的画面都在文件里，断网也能打开；Captae 开着就放进素材库。
- **复刻整站**：右键「复刻整站…」，把网页（可以连同链接到的同站网页，最多 30 页）打开时的每个请求原样录下来放进素材库；以后打开时 Captae 在你的电脑上回放，原网站的脚本照样运行，能点能翻页，断网也行。
- **用 AI 复刻成可改的工程**：电脑上装着 [magpie](https://github.com/yetone/magpie) 时，可以让 magpie 里的模型照复刻下来的网页写一份干净的 HTML / CSS 工程，写好以后和原网页截图对照、差得多就再改（最多 3 轮）。用的是 magpie 里的模型额度。
- **AI 助手**：MCP 服务器提供下载、转换、字幕、剪辑、拼接、查素材库、搜字幕里的话、给素材分类、预设、发给 AI 等工具；还有几个看视频用的提示词模板（镜头和画面、结构、要点和金句、能剪出来的片段），由你自己的 AI 来跑。你可以整个关掉，或者只开放一部分，每次调用都有记录。
- **自己部署网页版**（1.0）：把 Captae 放在自己的 NAS、VPS 或云平台上，用浏览器打开，界面和桌面端是同一套（见下面「自己部署网页版」）。
- **手机和 iPad**：iPhone、iPad、Android 上的 Captae 还在做，之后单独发布（见下面「手机和 iPad」）。
- **文件名和文件信息**：文件名可以带上作者、日期、网站、编号、清晰度，也能按作者或网站分文件夹（设置 › 下载 ›「文件名」）。B 站分 P 的标题太长时留住每一集自己的名字，也可以只用分集名。下好的视频和音频里写着标题、作者、日期、封面和章节，换个播放器也看得到；不想要可以关掉。
- **多种语言**：界面、提示和命令行支持简体中文、English、繁體中文、日本語、한국어、Deutsch、Español、Français，默认跟随系统，设置里可以换。
- **深色外观**：设置 › 通用 ›「外观」里选跟随系统（默认）、浅色或深色，桌面端和网页版都有。

| | |
|---|---|
| ![素材库](screenshots/library.jpg) | ![上手引导](screenshots/onboarding.jpg) |
| ![设置：已登录的网站](screenshots/settings.png) | ![AI 助手](screenshots/agent.png) |

## 只下一段

- 下载页输入框左下角的「+」›「只下一段…」，填开始和结束时间（写 `1:23` 或秒数，结束不填就下到最后）。默认按关键帧快速截，开头可能早一点；打开「精确剪切」精确到帧，要重新编码，慢一些。
- 网页视频（YouTube、B 站等）只下这一段，不用整个下完；直链和 M3U8 没法只下一段，先整个下完再截出这一段，只留片段。文件名和素材库里的标题后面带着时间段。
- 只下了一段的不算这个视频「下载过了」：插件上的下载按钮照旧，「发给 AI」也不会拿这一段当整个视频。
- AI 助手：`download` 的 `start`、`end`、`precise`。命令行：`captae download <链接> --section 1:23-4:56 [--precise]`。
- 已经下好的视频，用素材库的「剪辑」截一段。

## 去掉赞助片段

- 只支持 YouTube。在「设置 › 下载 › 去掉 YouTube 视频里的赞助片段」打开，以后下的都去掉，下面可以选去掉哪几种（赞助广告、自我推广、求点赞、片头、片尾、音乐视频里不是歌的部分）。只想这一次去掉或者不去，粘贴链接以后点输入框的「+」›「去掉赞助片段」。
- 哪里是赞助片段来自 [SponsorBlock](https://sponsor.ajay.app)，是观众自己标的（数据按 [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/) 提供）。没人标过的视频整个下载。查的时候只发出视频编号的哈希的前 4 位，对方不知道你下的是哪个视频。
- 下完以后再剪，不重新编码，画质不变。只能从关键帧剪，所以接缝处可能剩几秒没剪干净，正片不会少。之后在素材库里下网站字幕，时间会对上剪完的视频。
- 和「只下一段」一起用时不去掉。AI 助手：`download` 的 `skip_sponsors`。命令行：`captae download <链接> --skip-sponsors`。

## 录直播

- 读到正在直播的链接（含电台流）时，Captae 会说「这是正在进行的直播」，点「从现在开始录」才开始录。录制中在下载页、浏览器插件网页上的卡片、插件工具栏面板里都能点「停止并保存」，
  录到的部分整理成能播放的文件放进素材库；「取消录制」会删掉录到的，要先确认一次。直播自己结束了也会自动保存。
- 录过的直播链接不算「下载过了」：直播频道的链接每次录到的是不同的内容，插件按钮、清晰度菜单、工具栏面板都不会说「下载过了」。
- AI 助手让 Captae 录直播时，默认最多录 10 分钟（它可以说要录多久，最多 180 分钟），录满自动停止并保存；你也可以随时在 Captae 里提前「停止并保存」。
- 命令行：`captae download <链接> --record-live [--max-minutes N]`。不写 `--max-minutes` 就一直录；录制中按一次 Ctrl-C 停止并保存，再按一次直接退出——
  没来得及整理的原始数据会留着，命令行会告诉你在哪，7 天后自动删掉。
- Captae 在录制中途退出了，下次打开时会把录到的部分整理好放进素材库，并提示一次放在哪。

## 预览和剪辑

1.0 新加的。

- **预览**：在素材库里选中一条，右栏的小预览点了就播；旁边的「放大」把画面放到整页，右边是逐句字幕，点一句跳到那里。
  macOS 上播放器换成了 libmpv：MKV、WebM、AV1、10 位的 HEVC、多条音轨、内嵌字幕这些以前放不了的都能放，能调倍速、逐帧看、换字幕轨和音轨、调音量、全屏、截一帧存进素材库。
- **剪辑**：放大以后顶栏右边从「预览」换到「剪辑」。在时间轴上拖一下，或者播到想要的地方按 `I` / `O`，标出要留的一段，可以标很多段，右边「片段」里列着。
  导出选「无损」（不重新编码，每段从关键帧开始，所以起点可能早一点）或「精确」（到帧，要重新编码），「拼成一条」或「各自导出」。导出来的是新文件，放进素材库、挂在原来那条下面；原文件不动。
- **按字幕剪**：右边换到「逐句」，选中几句「删掉选中的」，或者「只留选中的」，时间轴上对应的段跟着变。留下的句子前后各多留一点（默认 0.3 秒，可以改）。没有字幕的先用「语音转文字」生成。
- 标的段和删的句子自动存着（存在素材库里），下次打开还在；⌘Z / Ctrl+Z 撤销，⇧⌘Z 重做。
- 快捷键：空格播放和暂停，`←` `→` 跳 5 秒，`↑` `↓` 音量，`M` 静音，`,` `.` 上一帧和下一帧，`[` `]` 慢一档和快一档，`S` 截一帧，`F` 全屏，`Esc` 回素材库，`?` 看全部。

限制：

- **Windows、Linux 这一版的预览还是系统自带的播放能力**（没有 libmpv）：能放哪些格式和以前一样，放不了的给「用默认程序打开」；有同一套控制条和剪辑，没有换音轨和截一帧，逐帧是按每秒 30 帧挪的。
- 「无损」把几段拼成一条时，接起来的地方会顿一下（每个接缝多出 0.1 秒左右，画面停两三帧）；要一帧不差用「精确」。
- 按字幕剪只到句子这一级，不到词。没有画中画。
- macOS 上拖窗口边缘改大小时，画面边上会短暂露出几个点的缝，停手就对齐。

## 双语字幕

在素材库里选中一条，右栏「处理 › 字幕」：

- **原文**：「网站自带字幕」直接下网站上的字幕（YouTube、B 站这类），没有的用「语音转文字」在本机识别。
- **译文**：打开「翻译成中文」（跟着界面语言），「译文从哪来」可以选视频自带的中文字幕、YouTube 自动翻译，或者设置里的 AI 模型。
  网站上的那条字幕按时间一句句对到原文上；YouTube 自动翻译有时要过几分钟才能再下，下不成时填了 AI 模型就自动换 AI 翻。
  AI 模型在「设置 › AI 模型」里选一家（DeepSeek、OpenAI……）、填上自己的密钥，本地的 Ollama、LM Studio 不用密钥。「模型」空着的（Gemini、Ollama、LM Studio）还要填模型名。这和连接「AI 助手」是两件事。
- **字幕里写**「原文 + 译文」就是双语：一句两行，译文在上，原文在下、小一号。
- **把字幕放进视频**（另存一份新视频，原文件不动）：
  - 「字幕轨」：不重新编码，几秒就好。播放器的字幕菜单里能开关、换语言（QuickTime、iPhone、Apple TV、IINA、VLC 都认），里面有「译文 + 原文」和只有原文两条。MP4 放进去的样子由播放器决定；MKV 带上下面选的样子。
  - 「烧进画面」：画进画面里，放到哪里都看得到，要重新编码、慢一些。样子有「半透明底」（一块半透明的暗底托着字）和「柔光」（没有底，字外面一圈柔和的暗光）。
- AI 助手的 `subtitle` 工具也能做：`translation_track` 指定用网站上的哪条字幕当译文，`embed` 选 `track` 或 `burn`，`burn_style` 选 `plate` 或 `glow`。

## 搜索

素材库顶上只有一个搜索框，结果分三组，从最确定的往下排：

- **标题和标签**。
- **字幕里说到的**：哪一句、第几秒，点了从那一秒播。两个字的中文词也搜得到（1.0 修的）。
- **画面相近的**（1.0）：按画面内容找镜头和图片，写一句话就行（「有猫的镜头」「a rocket launch」），中文、英文都可以。点一张小图从那一秒播。

搜画面怎么开始用：

1. 「设置 › 搜索」里点「下载」（第一次搜的时候也会问）。模型是 Google 的 SigLIP 2，macOS 上约 412 MB，Windows、Linux 上约 785 MB，从 Hugging Face 下到 Captae 的数据目录里。
2. 下好以后 Captae 在后台空闲的时候把素材库里的视频和图片看一遍（每个镜头取一帧，长镜头每 30 秒再取一帧，一条素材最多 480 帧），可以暂停。看过的才搜得到；模型没下、还没看完的时候，画面那一组的位置上是一行状态，另外两组照常。
3. 模型只在你的电脑上运行，画面和你搜的话都不发给任何服务。

限制：

- 画面那一组是「相近」，不是精确结果，小标题旁边一直写着「按画面内容找的，不一定都对」。在我们自己的一个小测试集上（498 帧，中英文各 15 条查询），前 5 条里有对的：英文 100%，中文 87%；中文更容易混进不相干的画面，素材库里没有的东西偶尔也会出几张沾边的。
- 模型下好以后 Captae 会先自己检验一遍，这台电脑上算不对的话会说「搜画面在这台电脑上用不了」，标题和字幕照常能搜。
- 不下模型就什么都不占；下了以后不想要，可以在「设置 › 搜索」里关掉、删掉模型。
- AI 助手：`search_cues` 搜字幕里的话，`search_frames` 搜画面（要先在 Captae 里下好模型）。

## 加入 Apple Music（macOS）

素材库里的一首歌或者一条 MV，右键「加入 Apple Music…」（详情里也有这颗按钮），Captae 把它整理好，加进「音乐」App 的「Captae」播放列表：

- **认歌**：用 Shazam 认出是哪首歌，从 Apple 的目录补上歌名、歌手、专辑、年份、曲序和封面；认不出就按视频标题去搜。加入之前每一项都能改，封面可以换成视频画面，或者从电脑里选一张。
- **歌词**：到 AMLL TTML 歌词库和 LRCLIB 找，找到的写进歌曲信息（「音乐」里看到的是纯文本歌词），带时间的另存一份 TTML 放在素材旁边。视频自带的字幕、自己贴的歌词也能用。
- **MV 前后多出来的片头片尾**：只要音频时默认剪掉（靠认歌时得到的时间对应），加入之前可以关。
- **形式**：只要音频（.m4a），或者音乐视频（.m4v）；默认用哪一种在「设置 › Apple Music」里选。
- **在本机对歌词时间**（可选）：歌词只有文字、或者时间和这段声音对不上时，装了语音识别可以在本机把时间对上；再装「更准的对时间」（下载约 2.1 GB，要 Python 3.10–3.13），中文歌会准不少。

要知道的：

- 只有 Mac 版桌面端有这个功能；Windows、Linux、网页版和手机上没有这个入口。
- 第一次加入时系统会问是否允许 Captae 控制「音乐」，允许就行。没允许的话，文件改放进「自动添加到音乐」文件夹，「音乐」开着时会自己收进去。
- 会联网的地方：认歌时把几段声音的指纹（不是声音本身）发给 Apple 的 Shazam（「设置 › Apple Music」里可以关）；专辑信息和封面问 Apple 的 iTunes 查询接口，作曲问 MusicBrainz（发的是编号，或者歌名和歌手）；
  歌词问 GitHub 上的 AMLL 歌词库和 LRCLIB（发的是编号，或者歌名、歌手、专辑和时长）；语音识别和「更准的对时间」的组件从 PyPI、Hugging Face 下载，只在你点了下载以后。这些请求都走 Captae 的代理设置。
- 现在还不能：改「音乐」里已经加过的那一首（只能「改了再加」一份）；从浏览器插件、AI 助手和命令行加入。

## 连接 AI 助手

在 Captae 的「AI 助手」页：

- **Claude Desktop、Cursor**：点「一键写入」，先给你看会改哪个配置文件、加什么，确认了才写；写好以后重启 AI 助手。
- **Claude Code**：在终端里运行页面上那一行，形如 `claude mcp add captae -- /Applications/Captae.app/Contents/MacOS/captae mcp --stdio`。
- **其他支持 MCP 的 AI 助手**：MCP 命令是 `<Captae 的位置>/Contents/MacOS/captae mcp --stdio`（Windows 是安装目录里的 `captae.exe`，Linux 是 `/usr/lib/Captae/captae`；stdio 方式）。支持 Skill 的，点「导出 Skill 文件」，放进它的 skills 文件夹（内容同 `skills/captae/SKILL.md`）。

页面上可以整个关掉 AI 访问，或者单独关掉某个工具；高级模式打开后 AI 才能自己传 yt-dlp、aria2、ffmpeg 的参数。AI 助手看不到你的登录状态（cookie）；它让 Captae 下载时，和你自己下载一样会带上你在 Captae 里登录过的网站。它做过的每件事都记在「AI 最近做了什么」里。

## 支持范围

下载和处理靠的那一整套，1.0 起叫 **Captae Engine**：Captae 自己写的几个网站的解析（抖音、小红书图文、微信视频号、B 站分 P），加上 yt-dlp、FFmpeg、aria2、deno 这几个独立的开源程序。
「设置」里的 Captae Engine 卡列着每一样的版本和许可证，能看许可证全文。yt-dlp 每天自动检查更新；Captae 自己的网站解析跟着 Captae 的版本走。

- 网页视频大多靠附带的 [yt-dlp](https://github.com/yt-dlp/yt-dlp)，覆盖上千个网站。网站改版以后 yt-dlp 可能暂时读不了，
  Captae 会说「Captae 暂时读不了这个网站（可能是网站改版了）」，引导你用浏览器插件在网页里下（插件直接拿网页里正在播放的媒体地址）。
- **抖音**由 Captae 自己读。桌面端在看不见的网页里读；1.0 起命令行和 AI 助手在桌面端没开时也读得了，用的是附带的 deno 运行抖音网页自己的签名脚本。这条路跟着抖音的校验方式走，抖音改了就可能暂时读不了。
- yt-dlp 本来就不支持的网站、图片帖（Flickr、pixiv……）同样引导用插件；小红书图文、抖音图集在 Captae 里粘链接也能下。
- **微信视频号**：粘分享出来的链接（`weixin.qq.com/sph/…`）能下，画质是分享预览用的那一档（常见 720p），不是原画。借你在 Captae 里登录的腾讯元宝来解析，元宝账号有被封的先例，建议登录一个不常用的号；第一次下之前 Captae 会把这些说清楚。视频是加密的，下完在你的电脑上解开。网页版的视频号地址不行。
- **不做 DRM**：Netflix、Disney+、Spotify、Apple Music、各家视频网站的 VIP 内容这类受数字版权保护的，Captae 认出来就直接说不能下载，不会尝试绕过。会员内容没登录只能拿到试看片段时，也算失败、不入库。
- 不自动识别或代填验证码：遇到人机验证，Captae 打开网页让你自己点。

**请只下载你有权下载的内容，遵守网站的服务条款和你所在地的法律。** Captae 是一个工具，怎么用由你负责。

## 下载

到 [Releases](https://github.com/sol1560/Captae/releases/latest) 下载最新版：macOS 12.3 及以上的 `.dmg`（Apple Silicon 用 `_aarch64.dmg`，Intel 芯片用 `_x64.dmg`）、Windows 10 / 11（x64）的 `-setup.exe`、Linux（x86_64）的 `.deb` 和 `.AppImage`。
同一个页面上有每个文件的 SHA256，以及附带的 GPL 程序（FFmpeg、aria2、yt-dlp，1.0 起还有 mpv）的源码包。
<!-- 发版占位（README-1）：1.0 的 Release 发出来以后核对这一句：源码包里要有 mpv 0.42.0，和服务器 full 镜像里 PyAV 自带的那份 FFmpeg 的源码包（见 HANDOFF「1.0 发版的顺序」）。核对完删掉这条注释。 -->

服务器镜像不在这个页面上，见下面「自己部署网页版」。手机 App（iPhone、iPad、Android）还在做，之后单独发布。
<!-- 发版占位（README-2）：手机 App 发布以后，在这里补上入口：iOS 的 TestFlight / App Store 链接；Android 的 APK 在哪个 Release、签名证书的 SHA-256 指纹、F-Droid 仓库的地址和指纹（走哪条路用户还没定）。 -->

界面有 8 种语言（简体中文、English、繁體中文、日本語、한국어、Deutsch、Español、Français）。简体中文以外的都是 AI 翻译的，还没请母语的人看过，
哪里读着别扭欢迎提 Issue 或 PR（写法见 `docs/I18N.md`）。

## 安装（macOS，Apple Silicon）

1. 打开 `Captae_<版本>_aarch64.dmg`（Intel 芯片的 Mac 用 `_x64.dmg`，1.1.0 起有；没有搜画面，重新编码只用 CPU），把 Captae 拖进 Applications（「应用程序」文件夹）。
2. 安装包用 Apple 的开发者证书签了名，经过 Apple 公证。第一次打开时系统会问一句「是从互联网下载的，确定要打开吗？」，点「打开」就行。
   自己从源码打的包没有公证（见下面「开发」），第一次打开会被系统拦：到「系统设置 › 隐私与安全性」底部点「仍要打开」。
3. 下载、转换、加速要用的 yt-dlp、deno、ffmpeg、aria2 都在安装包里，不用另外装。
4. 语音转文字第一次用时在上手引导或设置里点「下载」（会装约 60 MB 的组件和约 480 MB 的识别模型，放在 Captae 的数据目录里）。
5. 从旧版升级：直接替换「应用程序」里的 Captae。素材库、标签、设置、没下完的任务都会保留。之后要退回旧版的话，素材库照常能用，
   但在旧版里改过设置后，新版才有的几项（自动更新下载引擎、代理、也读取浏览器里的登录状态）会回到默认；
   旧版的命令行或 AI 助手下载时，下载页里没下完的任务可能从列表里消失（下到一半的文件还在）。

## 安装（Windows 10 / 11，x64）

1. 运行 `Captae_<版本>_x64-setup.exe`。装给当前用户（默认 `%LOCALAPPDATA%\Captae`），不要管理员权限；电脑上没有 WebView2 时安装程序会自动下载。
2. 这一版安装程序没有代码签名，Windows 会弹「Windows 已保护你的电脑」：点「更多信息」再点「仍要运行」。
3. yt-dlp、deno、ffmpeg、aria2 都在安装包里。数据在 `%LOCALAPPDATA%\Captae\data`，下载默认存到「视频 › Captae」。
4. 卸载：「设置 › 应用」里卸载 Captae。默认留下数据（素材库、设置、登录状态），勾「删除应用程序数据」才一起删；下载的视频永远不删。
5. 「也读取浏览器里的登录状态」在 Windows 上只能读 Firefox：Chrome、Edge 等给登录信息加了只有它们自己能解开的加密。要登录的网站请在 Captae 里登录，或用浏览器插件带上登录状态。

## 安装（Linux，x86_64）

- **deb**（Ubuntu 22.04 及以上、Debian 12）：`sudo apt install ./Captae_<版本>_amd64.deb`（会一起装上播放视频要的 GStreamer 组件）。程序在 `/usr/lib/Captae/`，应用菜单里有 Captae。
- **AppImage**（其他发行版，glibc 2.35 及以上）：`chmod +x Captae_<版本>_amd64.AppImage` 后直接运行。
- 数据在 `~/.local/share/captae`，下载默认存到「视频 › Captae」（XDG 的视频目录）。
- 读浏览器里的登录状态时，Chrome 系浏览器要系统的密钥环（GNOME Keyring / KWallet）解锁；Flatpak、Snap 版浏览器读不到。

## 更新

- 0.3.0 起 Captae 能在应用里更新自己：每天向 GitHub 查一次有没有新版本（只查版本号，不发送任何个人信息）。有新版本时在后台下载、核对签名，
  侧栏会出现「更新到 x.y.z」，点「重新打开」就是新版；不点的话，下次退出 Captae 时装上。「设置 › 关于 Captae」里能手动检查更新，也能关掉「自动更新 Captae」（关掉以后照样每天查，只是要你自己点「下载并更新」）。
- 中文界面第一次打开时会问要不要加入用户交流群（微信群、QQ 群），只问一次，以后在「设置 › 关于 Captae」里找；显示二维码之前向 GitHub 读一次最新的群二维码，不发送任何个人信息。
- **0.2.0 不会自己更新**：从 [Releases](https://github.com/sol1560/Captae/releases/latest) 手动下载、装一次 0.3.0 或更新的版本，之后就能在应用里更新了。
- macOS：要把 Captae 拖进「应用程序」文件夹再打开（在磁盘映像里直接打开的不能自动更新）。不是管理员的账号更新时系统会要管理员密码。
- Windows：更新时会运行新版的安装程序，只显示一个进度条，装完自动打开。
- Linux：deb 版点「重新打开」时系统会要密码（`pkexec`），所以退出时不自动装；AppImage 版直接换掉那个 `.AppImage` 文件（它所在的文件夹要能写）。
- 浏览器插件跟着更新：Captae 更新以后，插件会自己从插件文件夹重新加载一次。插件是从别的文件夹装的话，工具栏面板会提示，到扩展程序页面点「重新加载」就行。

## 装浏览器插件

macOS 上支持 Chrome（含 Beta、Dev、Canary、Chrome for Testing）、Chromium、Edge（含 Beta、Dev、Canary）、Brave、Vivaldi、Opera、Opera GX、Arc、Aside、115 浏览器，共 17 家；
Windows 上支持 Chrome、Chromium、Edge 各渠道、Brave、Vivaldi、Opera、Opera GX、Arc、115 浏览器；Linux 上支持 Chrome、Chromium、Edge、Brave、Vivaldi、Opera、115 浏览器（Flatpak 版要按「浏览器插件」页的提示放宽一次沙盒，Snap 版 Chromium 多半连不上）。不支持 Firefox、Safari。
插件还没上架商店，要用开发者模式加载：

1. 打开 Captae，到侧栏的「浏览器插件」页（或者上手引导第 2 页），选你用的浏览器，点「安装插件」：它会打开这个浏览器的扩展程序页，并在访达（Windows 是文件资源管理器，Linux 是文件管理器）里显示插件文件夹。
2. 在扩展程序页右上角打开「开发者模式」。
3. 点「加载已解压的扩展程序」，选中插件文件夹（macOS 是「影片 › Captae」里的 `Captae Extension`，Windows 是安装目录里的 `extension`，Linux 的 deb 是 `/usr/lib/Captae/extension`、AppImage 是 `~/.local/share/captae/extension`；「浏览器插件」页上能复制位置）。macOS 上也可以把这个文件夹从访达直接拖进扩展程序页。
4. 回到 Captae，看到「已连上」就好了。Captae 每次启动会给装了的浏览器登记插件要用的连接程序，不用手动设置。

## 登录要登录的网站

- **在 Captae 里登录**：任务显示「要登录」时点「登录 X」，会打开一个单独的登录窗口（网页是网站自己的登录页，上面的工具条显示你正在哪个网站输密码）。
  登录好窗口自动关上，等着的任务接着下。也可以在「设置 › 已登录的网站」里主动登录、退出。人机验证同理：在窗口里点完验证，再点「完成」。
- **在浏览器里登录**：登录窗口里用不了通行密钥，点密码框也不会弹出存好的密码（macOS 只给浏览器开放这些）。要用它们，点工具条上的「在浏览器里登录」：
  Captae 在装了插件的浏览器里打开这个网站的登录页，在那里登录好，插件把登录状态交回 Captae，窗口自动关上、任务接着下（要先装好浏览器插件）。
- **导入 cookies.txt**（1.0）：「设置 › 已登录的网站」里点「导入 cookies.txt…」，选一个浏览器扩展或 yt-dlp 导出的 Netscape 格式 cookies.txt。
  只导入 Captae 认得的网站（YouTube、哔哩哔哩、X、抖音这些），导进来的和在 Captae 里登录的一样存在登录窗口的存储里，在同一个地方「退出」。
- **用浏览器插件带上浏览器里的登录状态**：插件面板里「带上这个网站的登录状态」默认开着（按网站分别记），在浏览器里登录过的网站，用插件下载时直接能下。
- **读取浏览器里的登录状态**：设置里「也读取浏览器里的登录状态」默认关。打开后粘贴链接下载也会用浏览器的登录状态（读 Chrome 会弹钥匙串授权，读 Safari 要给 Captae「完全磁盘访问权限」）。
- YouTube 例外：默认不带登录状态，只在年龄限制、会员视频、要确认不是机器人时才带（用账号大量下载，账号可能被 YouTube 限制），第一次带时会提示一句。
- 登录状态只留在这台电脑上：Captae 里的登录存在登录窗口自己的存储里，下载时临时写给下载引擎、用完就删；插件带来的只用这一次。

## 手机和 iPad

iPhone、iPad 和 Android 上的 Captae 还在做，没有和 1.0 一起发布，之后单独发布。现在桌面端和网页版的设置里没有「手机」这一组，也不能配对。

> 手机 App 还没有发布到 App Store、TestFlight、GitHub Release 或 F-Droid。代码在仓库里（`apps/ios`、`apps/android`），可以自己从源码编（见下面「开发」），但配对电脑和自己的服务器要等手机 App 发布时才能用。

在那之前，iPhone 和 iPad 上可以先用[快捷指令](apps/shortcuts/README.md)：把抖音、小红书的视频和图文、B 站的视频存进「照片」，或者把链接交给你的 Mac、自己的服务器下载。
<!-- 发版占位（README-3）：手机 App 发布以后，把上面这句换成各自的下载入口和怎么装（和 README-2 是同一批信息）。 -->
<!-- 手机 App 发布时：这一节原来写的「能做什么」「限制」在推迟手机版的那一次提交之前的 README 里，放回来、照当时的情况核对一遍。 -->

## 自己部署网页版

1.0 新加的。Captae 也能跑在你自己的 NAS、VPS 或者云平台上，用浏览器打开：下载的东西存在服务器上，在浏览器里看、剪、转换，界面和桌面端是同一套。只有一个主人，用通行密钥登录。
怎么做、要花多少钱、放在公网上要注意什么，都在[部署文档](docs/DEPLOY.md)里。三种办法：

| | 适合 | 怎么开始 |
|---|---|---|
| **Docker** | 有 NAS、VPS 或者一台一直开着的电脑 | 一份 `compose.yaml`，见下面；https 有三种现成的做法（反向代理、Cloudflare Tunnel、Tailscale） |
| **Railway** | 不想管机器 | [部署文档第 3 节](docs/DEPLOY.md#railway)，用 Railway 的命令行和仓库里的 `deploy/railway/railway.ts` |
| **Cloudflare** | 不想管机器，用得不多（没人用时休眠） | [部署文档第 4 节](docs/DEPLOY.md#cloudflare)，`deploy/cloudflare/` 里 `npx wrangler deploy`；文件放在你自己的 R2 桶里，要 Workers 付费版 |

> Railway 和 Cloudflare 的一键部署按钮还没有，照部署文档里的命令做。
<!-- 发版占位（README-5）：Railway 的模板在控制台里建好、发布以后，在表里 Railway 那一行加上 Deploy 按钮。 -->
<!-- 发版占位（README-6）：Cloudflare 的 Deploy 按钮试通以后（要先有公开镜像），在表里 Cloudflare 那一行加上；试不通就保持现在这句。 -->

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/compose.yaml
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE     # 认领码，第一次打开 http://localhost:8787 时要输
```

第一次打开：输认领码（证明你是部署它的人）→ 创建通行密钥 → 存好 8 个恢复码 → 填代理（可以跳过）→ 进主界面。

**浏览器插件连自己的服务器**：点工具栏上的 Captae 图标 ›「连接我的 Captae 服务器」，填服务器的地址，在服务器的页面上核对配对码、点「允许」。之后面板里「下载到」可以选「这台电脑」或「我的服务器」；
要登录才能看的网站，在那个网站的页面上从面板把登录状态交给服务器。步骤和要注意的见[部署文档第 11 节](docs/DEPLOY.md#extension)。

限制：

- **通行密钥只在 https（或者 `http://localhost`）下能用**。用 `http://192.168.x.x:8787` 这样的局域网地址打开时要么配 https，要么改用访问密码（走 http 时是明文传的，只适合自己家的网络）。
- **和桌面端不一样的**：没有登录窗口（要登录的网站靠上传 `cookies.txt` 或者用插件交登录状态）；没有剪贴板提示、应用内更新（换镜像来更新）、「AI 助手」页（AI 助手连的是电脑上的 Captae）；「在访达中显示」换成「下载到这台设备」；
  播放器是浏览器自己的，没有截一帧；浏览器插件的「存网页」「复刻整站」「发给 AI」还是交给电脑上的 Captae，服务器不做。
- **浏览器放不了的编码**（HEVC、AC3 等，各浏览器不一样）会说明是画面还是声音放不了，给「下载到这台设备」和「转一份能放的」。
- **语音转文字和搜画面不在默认的镜像里**，要用 `full` 镜像（大一些，建议 2 GB 内存以上）；搜画面在服务器上默认关着。
- 机房的出口地址上，有的视频网站会要验证或者不让读，可能要配代理。
- 链接指向你内网的，Captae 会拦（下载工具自己跟的跳转也查）；放在公网上、或者内网里有不设防的服务时，再加一道保险：照[部署文档 2.4](docs/DEPLOY.md#egress) 把容器的出口管起来。防什么、不防什么见[部署文档第 12 节](docs/DEPLOY.md#security)。
- 这些没有验证过：真的群晖、威联通等 NAS；真的指纹、面容（测试用的是浏览器的虚拟认证器）；Safari、Firefox 和手机上的浏览器。

## 开发

需要 Rust、Node；跑端到端测试还要本机有 ffmpeg、aria2c、yt-dlp（`brew install ffmpeg aria2 yt-dlp`）。

```
cd apps/desktop && npm ci                         # 界面的依赖（第一次）
cargo test -p captae-core                         # 核心库单元测试 + 端到端
cargo test -p captae-desktop                      # 桌面端的命令白名单、登录窗口规则、路由
cd apps/desktop && npx tsc --noEmit -p .          # 界面类型检查
cd apps/desktop && npm run build:mock             # 演示版：用浏览器打开 dist-mock/index.html?mock，不用后端就能看全部界面
cd apps/desktop && npm run build:popup            # 构建插件的工具栏面板到 extension/popup/
cargo run -p captae-cli -- mcp --stdio            # MCP 服务器
cargo test -p captae-api -p captae-server         # 后端接口和网页版的服务器程序
cd apps/desktop && npm run build:web              # 网页版的界面（dist-web/）
deploy/docker/build.sh --platforms linux/amd64 --variants default   # 在本机构建服务器镜像（要 Docker；--help 看全部选项）
```

手机 App（要 Xcode 和 xcodegen；Android 要 Android SDK 和 NDK）：

```
cargo test -p captae-mobile -p captae-remote      # 手机端的 Rust 核心、和电脑说话的那一层
scripts/mobile/build-rust-ios.sh                  # iOS：编 Rust 核心，再 cd apps/ios && xcodegen generate，用 Xcode 打开 Captae.xcodeproj
scripts/mobile/build-rust-android.sh              # Android：编 Rust 核心
scripts/mobile/android-engine/build.sh            # Android：编手机上用的下载引擎（Python、yt-dlp、FFmpeg、QuickJS）
cd apps/android && ./gradlew :app:assembleDebug   # Android：出 APK
```

开发版桌面端要换一个标识编译、设测试数据目录再运行，不然会被交给正在用的 Captae、读写正式的数据：

```
TAURI_CONFIG='{"identifier":"app.captae.dev"}' cargo build -p captae-desktop
CAPTAE_HOME=<测试目录> target/debug/captae-desktop
```

在别人正用着的电脑上实测时，测试版要藏着窗口跑、用完正常退出（不要 `kill -9`），做法和调试开关见 `docs/DESIGN.md` 第 11 节。

开发时加载插件：`chrome://extensions` 打开开发者模式，加载仓库里的 `extension/`。

打包：

```
cargo install tauri-cli --version "^2.12" --locked   # 只需一次
scripts/build-release.sh                          # 给这台 Mac 的芯片打：准备附带程序、打 dmg、检查；编译时去掉本机路径（程序里不带打包人的用户名）；做 dmg 要 Python 3.11 以上，从源码编附带的 aria2 要 pkg-config，Intel 的 Mac 上还要 nasm
                                                  # 钥匙串里有 Developer ID 证书、配了公证凭据时自动签名、交给 Apple 公证（见 docs/DESIGN.md 第 12 节）
```

更多：交接文档 `HANDOFF.md`（现状、测试情况、还没做的）、设计和架构 `docs/DESIGN.md`、界面规范 `docs/design/README.md`、动效规范 `docs/MOTION.md`、多语言 `docs/I18N.md`、
部署 `docs/DEPLOY.md`、安全问题怎么报告 `SECURITY.md`、许可证和商业模式 `docs/LICENSING.md`、给 AI 助手的说明 `skills/captae/SKILL.md`。

## 许可证

Captae 自己的代码是 AGPL-3.0-or-later 许可（`LICENSE`）。安装包附带的 yt-dlp、FFmpeg、aria2 是独立程序，各自保留自己的许可证（含 GPL）；
macOS 版的播放器用的 libmpv（mpv，GPL-2.0-or-later）是加载进 Captae 进程的库。搜画面的模型 SigLIP 2（Google，Apache-2.0）用到时才下载，不在安装包里。
界面用到的开源组件、字体和图片，服务器镜像和手机 App 里带的东西，见 `THIRD_PARTY_NOTICES.md` 和 `licenses/`。

## 赞助

<a href="https://volae.net"><img src="docs/sponsors/volae.png" alt="Volae" height="64"></a>

感谢 **[Volae](https://volae.net)** 赞助 Captae。

Volae 是客户关系和增长系统，卖给公司或个人的生意都能用。客户散在邮件、聊天、社媒和外联里，Volae 把每个人合成一份档案
（从哪来、问过什么、买过什么，卖给公司的按公司归在一起），再交给一个一直在线的「同事」，按你开的 mission 去拉新和管老客户，只有要你判断的才放进「等你」。

- **SEO 和 GEO**：拿买家真会问的问题去问 ChatGPT、Perplexity、Gemini 等 AI，看它们提不提你、怎么说你、引用了谁；说错了就写好官网的改动等你批，上线后再问一遍看改过来没有。
- **社媒运营**：在 14 个平台上找和你有关的讨论，写好回复、先预演一遍，你点头再发。
- **B2B 获客**：找对口的公司和本地商家，先写几封样信给你看，按你认可的写法发第一封和后面的跟进。
- **老客户**：回收件箱里的来信、看客户健康度、写回访信；来信里反复出现的问题会变成内容和外联的选题。
- **上手**：贴一个网址就行。同事读完你的网站，最多问 4 个问题，说出它对你的产品、买家和竞品的判断，给出第一份计划，不用先填表、连账号。
- 网页里能用，也能在自己的 Claude Code / Codex 里用。各档功能一样、只差额度；免费开始，绑卡送 200 额度（绑卡不扣钱）。

## 友情链接

- [LINUX DO](https://linux.do)：中文技术社区，聊开发、AI、开源软件和各种好用的工具。


<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date&theme=dark" />
  <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
  <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
</picture>
