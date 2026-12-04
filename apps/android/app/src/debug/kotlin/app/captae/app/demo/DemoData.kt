package app.captae.app.demo

import android.content.Intent
import app.captae.app.R
import app.captae.app.model.Asset
import app.captae.app.model.Computer
import app.captae.app.model.DownloadItem
import app.captae.app.model.Engine
import app.captae.app.model.ErrorCode
import app.captae.app.model.Failure
import app.captae.app.model.Job
import app.captae.app.model.JobState
import app.captae.app.model.Phase
import app.captae.app.model.Variant
import app.captae.app.model.Where

/**
 演示数据：照 work/mobile/design/BRIEF.md 第 3 节，和 iOS 版用同一套标题、数字和说法。
 接上 Rust 核心以后这里只给设计稿和调试用，所以整个文件、演示用的剧照（res/drawable-nodpi/still_*.jpg）都放在 `app/src/debug`，只编进 debug 包。
 release 包里是 `app/src/release` 的同名文件：一样的名字、全是空的。两份要一起改（名字对不上 release 就编不过）。
 */
object DemoData {

  val mac = Computer(name = "Sol 的 MacBook Pro", online = true, version = "0.2.0", running = 3, lastSeen = "刚刚")
  val macOffline = mac.copy(online = false, running = 0, lastSeen = "今天 14:02")

  // ---------------- 下载任务 ----------------

  private val probing = Job(
    id = 1, title = "youtube.com/watch?v=aqz-KE-bpKQ", src = "youtube.com/watch?v=aqz-KE-bpKQ",
    url = "https://www.youtube.com/watch?v=aqz-KE-bpKQ", plat = "youtube", eng = Engine.YtDlp, fmt = "MP4",
    state = JobState.Run, phase = Phase.Probe,
  )

  private val tosVariants = listOf(
    Variant(r = "3840×1714", p = "2160p", b = 15_000.0, mb = 1400.0, uri = "2160/index.m3u8"),
    Variant(r = "1920×856", p = "1080p", b = 4_500.0, mb = 420.0, uri = "1080/index.m3u8"),
    Variant(r = "1280×534", p = "720p", b = 2_250.0, mb = 210.0, uri = "720/index.m3u8"),
    Variant(r = "854×356", p = "480p", b = 1_200.0, mb = 112.0, uri = "480/index.m3u8"),
  )

  private val picking = Job(
    id = 2, title = "Tears of Steel · 完整版", src = "mango.blender.org/tos/master.m3u8",
    url = "https://mango.blender.org/tos/master.m3u8", eng = Engine.Hls, fmt = "M3U8 → MP4", dur = "12:14",
    thumb = "still:tos_01", state = JobState.Run, phase = Phase.Pick, vars = tosVariants, vIdx = 0,
  )

  private val sintel = Job(
    id = 3, title = "Sintel · 完整版短片", src = "bilibili.com/video/BV1qJ411m7Sg",
    url = "https://www.bilibili.com/video/BV1qJ411m7Sg", plat = "bilibili", eng = Engine.YtDlp, fmt = "MP4 · 1080p", dur = "14:48",
    thumb = "still:sintel_1", size = 312.0, got = 143.0, speed = 6.4, state = JobState.Run, phase = Phase.Dl,
  )

  private val elephants = Job(
    id = 4, title = "Elephants Dream", src = "cdn.example.org/ed/1080/index.m3u8",
    url = "https://cdn.example.org/ed/1080/index.m3u8", eng = Engine.Hls, fmt = "M3U8 → MP4", dur = "10:54",
    thumb = "still:ed_emo_proog", size = 286.0, got = 107.0, speed = 4.8, state = JobState.Run, phase = Phase.Dl,
  )

  private val tosTrailer = Job(
    id = 5, title = "Tears of Steel · 预告片", src = "mango.blender.org/download/tears_of_steel_trailer.mp4",
    url = "https://mango.blender.org/download/tears_of_steel_trailer.mp4", eng = Engine.Aria2, fmt = "MP4", dur = "1:04",
    thumb = "still:tos_05", size = 96.0, got = 62.0, state = JobState.Pause, phase = Phase.Dl,
  )

  private val sintelTrailer = Job(
    id = 6, title = "Sintel · 预告片", src = "download.blender.org/durian/trailer/sintel_trailer-1080p.mp4",
    url = "https://download.blender.org/durian/trailer/sintel_trailer-1080p.mp4", eng = Engine.Aria2, fmt = "MP4", dur = "0:52",
    thumb = "still:sintel_3", state = JobState.Queue, phase = Phase.Probe,
  )

  /** 01-list：「在电脑上」4 个、「在手机上」2 个 */
  val downloads: List<DownloadItem> = listOf(
    DownloadItem(probing, Where.Computer, elapsed = "6.3s"),
    DownloadItem(picking, Where.Computer, pickLeft = 3),
    DownloadItem(sintel, Where.Computer),
    DownloadItem(elephants, Where.Computer, note = "网络有点不稳，正在自动重试", noteWarn = true),
    DownloadItem(tosTrailer, Where.Phone),
    DownloadItem(sintelTrailer, Where.Phone, queueAhead = 1),
  )

  /** 要登录哔哩哔哩的那条（01-errors、02-failed） */
  val needLogin = DownloadItem(
    Job(
      id = 11, title = "bilibili.com/video/BV1xx411c7mD", src = "bilibili.com/video/BV1xx411c7mD",
      url = "https://www.bilibili.com/video/BV1xx411c7mD", plat = "bilibili", eng = Engine.YtDlp, fmt = "MP4",
      state = JobState.Failed, phase = Phase.Probe,
      fail = Failure(ErrorCode.NeedLogin, "这个视频要登录哔哩哔哩才能看", site = "哔哩哔哩"),
    ),
    Where.Phone,
  )

  /**
   受版权保护、下不了的那条（01-errors）。
   iOS 那边这个位置是「YouTube 的视频在电脑上下」（上架版手机上不下 YouTube）；安卓是完整版，手机上能下 YouTube，
   这条说法不成立，换成同样「没有下一步按钮」的 DRM（errors.rs 的 Drm 说法），三条出错状态各是一种样子。
   */
  val drm = DownloadItem(
    Job(
      id = 12, title = "tv.example.com/watch/2041", src = "tv.example.com/watch/2041",
      url = "https://tv.example.com/watch/2041", eng = Engine.YtDlp, fmt = "MP4",
      state = JobState.Failed, phase = Phase.Probe,
      fail = Failure(ErrorCode.Drm, "这个视频受版权保护（DRM），Captae 不能下载"),
    ),
    Where.Phone,
  )

  /** 网络连不上的那条（01-errors）：手机自己没网，说法照 BRIEF */
  val offlineNet = DownloadItem(
    Job(
      id = 13, title = "vimeo.com/1084537", src = "vimeo.com/1084537", url = "https://vimeo.com/1084537", plat = "vimeo",
      eng = Engine.YtDlp, fmt = "MP4", state = JobState.Failed, phase = Phase.Probe,
      fail = Failure(ErrorCode.Network, "网络连不上，检查一下网络"),
    ),
    Where.Phone,
  )

  /** 01-errors：3 条出错 + 1 条正常 */
  val errorDownloads: List<DownloadItem> = listOf(
    DownloadItem(sintel, Where.Computer),
    needLogin,
    drm,
    offlineNet,
  )

  /** 正在录的直播（02-live：任务详情里「停止并保存」「取消录制」两颗并排的那一组） */
  val liveRecording = DownloadItem(
    Job(
      id = 21, title = "Blender Today Live", src = "youtube.com/watch?v=live-demo",
      url = "https://www.youtube.com/watch?v=live-demo", plat = "youtube", eng = Engine.YtDlp, fmt = "MP4", dur = "",
      thumb = "still:ed_platform", got = 86.0, speed = 1.2, state = JobState.Run, phase = Phase.Dl, live = true, recording = true,
    ),
    Where.Phone,
  )

  val sintelRunning: DownloadItem get() = downloads[2]
  val tosPicking: DownloadItem get() = downloads[1]

  // ---------------- 素材 ----------------

  val bbb = Asset(
    id = 101, kind = "video", title = "Big Buck Bunny · 60fps 4K",
    desc = "一只大兔子和三只捣蛋的啮齿动物。Blender 基金会 2008 年的开放电影。",
    url = "youtube.com/watch?v=aqz-KE-bpKQ", src = "YouTube", plat = "youtube", fmt = "MP4", width = 3840, height = 2160,
    dur = "10:34", size = "640 MB", thumb = "still:bbb_frank", tags = listOf("短片", "动画"),
    `when` = "今天 06:55", downloadedAt = "2026年11月24日 06:55", location = "相册 › Captae",
  )

  /** 手机上的素材（03-grid） */
  val phoneAssets: List<Asset> = listOf(
    bbb,
    Asset(id = 102, kind = "video", title = "Sintel · 预告片", src = "blender.org", fmt = "MP4", width = 1920, height = 818, dur = "0:52", size = "38 MB", thumb = "still:sintel_3", `when` = "今天 06:16"),
    Asset(id = 103, kind = "video", title = "Tears of Steel · 4K 片段", src = "blender.org", fmt = "MP4", width = 3840, height = 1714, dur = "3:12", size = "512 MB", thumb = "still:tos_05", `when` = "今天 03:57"),
    Asset(id = 104, kind = "audio", title = "Elephants Dream · 原声", src = "YouTube", plat = "youtube", fmt = "MP3", dur = "10:54", size = "15 MB", `when` = "昨天 04:57"),
    Asset(id = 105, kind = "video", title = "Sintel · 完整版短片", src = "哔哩哔哩", plat = "bilibili", fmt = "MP4", width = 1920, height = 818, dur = "14:48", size = "312 MB", thumb = "still:sintel_1", `when` = "昨天 03:57"),
    Asset(id = 106, kind = "video", title = "Elephants Dream · 片段 1", src = "X", plat = "x", fmt = "MP4", width = 1280, height = 720, dur = "0:30", size = "9.6 MB", thumb = "still:ed_platform", `when` = "11月22日"),
  )

  /** 电脑上的素材库（03-offline 变灰的那一屏；标题照 apps/desktop/src/dev/mock-library.ts） */
  val macAssets: List<Asset> = listOf(
    bbb.copy(location = "影片 › Captae"),
    phoneAssets[1],
    phoneAssets[2],
    phoneAssets[3],
    phoneAssets[4],
    Asset(id = 107, kind = "audio", title = "Sintel · 原声", src = "哔哩哔哩", plat = "bilibili", fmt = "MP3", dur = "14:48", size = "21 MB", `when` = "昨天 03:53"),
    Asset(id = 108, kind = "video", title = "Tears of Steel · 完整版", src = "blender.org", fmt = "MP4", width = 3840, height = 1714, dur = "12:14", size = "1.40 GB", thumb = "still:tos_01", `when` = "昨天 02:57"),
    phoneAssets[5],
  )

  const val MAC_ASSET_COUNT = 128

  /** 04-remote / 04-saving：电脑上的那一条 */
  val remoteAsset = macAssets[6].copy(
    desc = "Blender 基金会 2012 年的开放电影，真人和特效合成的科幻短片。",
    url = "mango.blender.org/tos/master.m3u8", downloadedAt = "2026年11月23日 02:57", location = "影片 › Captae · Sol 的 MacBook Pro",
  )

  // ---------------- 电脑 ----------------

  /** 05-offline：等电脑上线、回到同一个 Wi-Fi 后自动发过去的两条 */
  val waitingForMac: List<Pair<String, String>> = listOf(
    "Big Buck Bunny · 60fps 4K" to "youtube.com/watch?v=aqz-KE-bpKQ",
    "Sintel · 完整版短片" to "bilibili.com/video/BV1qJ411m7Sg",
  )

  // ---------------- 启动参数、起始状态、剧照（只有 debug 包里这一份是真的） ----------------

  /** 「关于」里要不要写剧照的来源（包里带着剧照才写） */
  const val HAS_STILLS = true

  /** 启动参数的名字：`captaeDemo=<编号>-<状态>` */
  const val EXTRA = "captaeDemo"
  private const val DEFAULT = "01-list"

  /** YouTube 的演示链接（输入卡、分享卡片） */
  private const val YOUTUBE_URL = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"

  /** 启动时带没带演示的参数；带了就是那一页的编号 */
  fun launchId(intent: Intent?): String? = intent?.getStringExtra(EXTRA)

  /** 演示剧照：`still:<名字>` → res/drawable-nodpi/still_<名字>.jpg。真数据（文件路径、网址）不走这里 */
  fun stillRes(thumb: String?): Int? = when (thumb) {
    "still:bbb_frank" -> R.drawable.still_bbb_frank
    "still:ed_emo_proog" -> R.drawable.still_ed_emo_proog
    "still:ed_platform" -> R.drawable.still_ed_platform
    "still:sintel_1" -> R.drawable.still_sintel_1
    "still:sintel_3" -> R.drawable.still_sintel_3
    "still:tos_01" -> R.drawable.still_tos_01
    "still:tos_05" -> R.drawable.still_tos_05
    else -> null
  }

  val ALL = listOf(
    "01-empty", "01-list", "01-list-mac", "01-list-scrolled", "01-errors", "01-list-large",
    "09-menu",
    "10-composer", "10-composer-reading", "10-composer-offline", "10-composer-section",
    "11-context",
    "03-grid", "03-grid-mac", "03-offline", "03-empty",
    "05-none", "05-online", "05-offline",
    "12-search",
    "02-running", "02-pick", "02-failed", "02-live",
    "04-video", "04-remote", "04-saving",
    "06-scan", "06-code", "06-failed",
    "07-main", "07-proxy", "07-about",
    "08-reading", "08-ready", "08-offline",
  )

  /** 编号 → 一屏的起始状态；认不出的编号退回 01-list */
  fun scene(id: String?): Scene = when (id ?: DEFAULT) {
    // 第一次打开、没配对：只有这台手机，空状态里内嵌输入卡
    "01-empty" -> Scene(downloads = DownloadsMode.Empty, computer = ComputerMode.None)
    // 01-list-scrolled、01-list-large、09-menu、11-context 都从 01-list 开始（滚、改字号、点、长按交给截图脚本）
    "01-list", "01-list-scrolled", "01-list-large", "09-menu", "11-context" -> Scene()
    "01-list-mac" -> Scene(device = DeviceScope.Mac)
    "01-errors" -> Scene(downloads = DownloadsMode.Errors)
    "10-composer" -> Scene(sheet = Sheet.Composer(YOUTUBE_URL))
    "10-composer-reading" -> Scene(sheet = Sheet.Composer(YOUTUBE_URL, ComposerMode.Reading))
    // iOS 上架版的 10-composer-redirect 在安卓没有（完整版手机上能下 YouTube）；同一个位置换成「选了发到电脑、电脑连不上」的提示（BRIEF 2.8 第 9 条）
    "10-composer-offline" -> Scene(computer = ComputerMode.Offline, sheet = Sheet.Composer(YOUTUBE_URL, ComposerMode.Offline))
    "02-running" -> Scene(sheet = Sheet.JobDetail(sintelRunning))
    "02-pick" -> Scene(sheet = Sheet.JobDetail(tosPicking))
    "02-failed" -> Scene(downloads = DownloadsMode.Errors, sheet = Sheet.JobDetail(needLogin))
    // 1.0 第 5 阶段 E2 补的两个：演示数据里原来没有、版式上有挤的风险的状态
    "02-live" -> Scene(sheet = Sheet.JobDetail(liveRecording))
    "10-composer-section" -> Scene(sheet = Sheet.Composer(YOUTUBE_URL, section = true))
    // 第一次用、什么都没有：没配对、没任务（下载条是「粘贴链接下载」）
    "03-empty" -> Scene(tab = Tab.Library, library = LibraryMode.Empty, downloads = DownloadsMode.Empty, computer = ComputerMode.None)
    "03-grid" -> Scene(tab = Tab.Library)
    "03-grid-mac" -> Scene(tab = Tab.Library, device = DeviceScope.Mac)
    "03-offline" -> Scene(tab = Tab.Library, device = DeviceScope.Mac, computer = ComputerMode.Offline)
    "04-video" -> Scene(tab = Tab.Library, push = Screen.AssetDetail(bbb, remote = false))
    "04-remote" -> Scene(tab = Tab.Library, device = DeviceScope.Mac, push = Screen.AssetDetail(remoteAsset, remote = true))
    "04-saving" -> Scene(tab = Tab.Library, device = DeviceScope.Mac, push = Screen.AssetDetail(remoteAsset, remote = true, saving = 0.62f))
    "05-none" -> Scene(downloads = DownloadsMode.Empty, computer = ComputerMode.None, sheet = Sheet.Computers)
    "05-online" -> Scene(sheet = Sheet.Computers)
    "05-offline" -> Scene(computer = ComputerMode.Offline, sheet = Sheet.Computers)
    "06-scan" -> Scene(downloads = DownloadsMode.Empty, computer = ComputerMode.None, push = Screen.PairScan)
    // 输入配对码是全高的 sheet，下面垫着没配对时的下载页
    "06-code" -> Scene(downloads = DownloadsMode.Empty, computer = ComputerMode.None, sheet = Sheet.PairCode())
    "06-failed" -> Scene(downloads = DownloadsMode.Empty, computer = ComputerMode.None, sheet = Sheet.PairCode(failed = true))
    "07-main" -> Scene(push = Screen.Settings)
    "07-proxy" -> Scene(push = Screen.SettingsProxy, proxyManual = true)
    "07-about" -> Scene(push = Screen.SettingsAbout)
    "08-reading" -> Scene(sheet = Sheet.Share(ShareMode.Reading))
    "08-ready" -> Scene(sheet = Sheet.Share(ShareMode.Ready))
    "08-offline" -> Scene(computer = ComputerMode.Offline, sheet = Sheet.Share(ShareMode.Offline))
    "12-search" -> Scene(tab = Tab.Search, query = "Sintel")
    else -> Scene()
  }
}
