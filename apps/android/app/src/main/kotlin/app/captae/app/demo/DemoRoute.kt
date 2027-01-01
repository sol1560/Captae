package app.captae.app.demo

import androidx.compose.runtime.Immutable
import app.captae.app.model.Asset
import app.captae.app.model.DownloadItem

/** 底部三个标签（BRIEF 2.2：下载 / 素材库 / 搜索；「电脑」标签去掉了，挪进「管理电脑」sheet） */
enum class Tab { Downloads, Library, Search }

/** 标题菜单选的设备（BRIEF 2.1）：全部设备 / 这台手机 / 配对的那台电脑 */
enum class DeviceScope { All, Phone, Mac }

enum class DownloadsMode { Empty, List, Errors }
enum class LibraryMode { Empty, Grid }
enum class ComputerMode { None, Online, Offline }

/** 推进来的页（每个标签自己的返回栈里） */
sealed interface Screen {
  /** 素材详情：手机上的、电脑上的、正在存到手机（progress 0–1）。seek：一打开就从第几秒放（搜索的台词、画面命中点进来） */
  data class AssetDetail(val asset: Asset, val remote: Boolean, val saving: Float? = null, val device: String? = null, val seek: Double? = null) : Screen
  data object Settings : Screen
  data object SettingsProxy : Screen
  data object SettingsAbout : Screen
  /** 开源许可里点开一项：许可证全文（assets/licenses/ 下的几个文件接在一起） */
  data class License(val title: String, val files: List<String>) : Screen
  /** 设置 › 已登录的网站 */
  data object LoginSites : Screen
  /** 网站的登录页、人机验证（全屏）。job：从哪个失败的任务点开的，登录好了重试它 */
  data class SiteLogin(val page: uniffi.captae_mobile.LoginPage, val job: ULong? = null, val verify: Boolean = false) : Screen
  /** 扫码配对（全屏取景）。输 6 位数是 sheet，见 [Sheet.PairCode] */
  data object PairScan : Screen
}

/** 输入卡的几种样子（BRIEF 2.4、2.6）：填链接、点了发送正在读取（流光）、选了发到电脑但电脑连不上时的提示 */
enum class ComposerMode { Edit, Reading, Offline }

/** 弹出来的东西（同一窗口里的覆盖层） */
sealed interface Sheet {
  data class JobDetail(val item: DownloadItem) : Sheet
  /** 分享卡片：演示数据时 mode 定样子；真数据时 url 是分享进来的链接，样子跟着读取的进度走 */
  data class Share(val mode: ShareMode, val url: String? = null) : Sheet
  /**
   输入卡：url 是一打开就填好的链接（从下载条「+」点开时剪贴板里是链接就填好）。
   mode = Reading 时 startedAt 是开始读取的时刻（「已经用了几秒」）；error 是加任务失败时的一句话（留在输入卡里，链接不丢）。
   */
  /** section：一打开「只下这一段」那一行就是开着的（只有调试版的演示入口 10-composer-section 用，看那一行的版式） */
  data class Composer(val url: String = "", val mode: ComposerMode = ComposerMode.Edit, val startedAt: Long = 0, val error: String? = null, val section: Boolean = false) : Sheet
  /** 管理电脑（配对、电脑列表、等电脑上线） */
  data object Computers : Sheet
  /** 输入配对码（BRIEF 2.8 第 6 条：两边都是 sheet，从「管理电脑」、扫码页进来）；failed 是配对码过期了 */
  /** 真数据时 name / host / port 是附近发现的那台电脑（6 位数配对连它） */
  data class PairCode(val failed: Boolean = false, val name: String? = null, val host: String? = null, val port: Int = 0) : Sheet
}

enum class ShareMode { Reading, Ready, Offline }

/**
 一屏的起始状态：哪个标签、看哪台设备、各页是什么状态、推进来的页、弹出来的东西。
 启动参数 `captaeDemo=<编号>-<状态>`（BRIEF 5.1 的文件名）对应一个 Scene：对照表和演示数据一起只编进 debug 包（[DemoData.scene]，
 `app/src/debug`）；release 包里那一份是空的（`app/src/release`），不认这个参数、不带演示用的标题和剧照。
 要真的操作才能截的几张（01-list-scrolled 往下滚、09-menu 点开设备菜单、11-context 长按）用同一个起始状态，截图脚本再去滚、点、长按。
 */
@Immutable
data class Scene(
  val tab: Tab = Tab.Downloads,
  /** null：按有没有配对过定（配对过是全部设备，没配对是这台手机） */
  val device: DeviceScope? = null,
  val downloads: DownloadsMode = DownloadsMode.List,
  val library: LibraryMode = LibraryMode.Grid,
  val computer: ComputerMode = ComputerMode.Online,
  val push: Screen? = null,
  val sheet: Sheet? = null,
  /** 代理设置页：手动、填了地址 */
  val proxyManual: Boolean = false,
  /** 搜索页一打开就填好的词 */
  val query: String = "",
)
