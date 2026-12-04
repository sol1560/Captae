package app.captae.app.demo

import android.content.Intent
import app.captae.app.model.Asset
import app.captae.app.model.Computer
import app.captae.app.model.DownloadItem

/**
 release 包里的「演示数据」：什么都没有。真的那一份（演示用的任务、素材、电脑、剧照、启动参数的对照表）在 `app/src/debug`，只编进 debug 包。
 这里留着同样的名字，是因为页面的代码里有「演示数据时怎么画」的分支；release 包从来走不到那些分支（[launchId] 恒为 null）。
 两份要一起改（名字对不上 release 就编不过）。
 */
object DemoData {
  val mac = Computer(name = "", online = false, version = "")
  val macOffline = mac
  val downloads: List<DownloadItem> = emptyList()
  val errorDownloads: List<DownloadItem> = emptyList()
  val bbb = Asset(id = 0, kind = "video", title = "", src = "", fmt = "")
  val phoneAssets: List<Asset> = emptyList()
  val macAssets: List<Asset> = emptyList()
  const val MAC_ASSET_COUNT = 0
  val remoteAsset = bbb
  val waitingForMac: List<Pair<String, String>> = emptyList()

  /** 包里没有演示用的剧照 */
  const val HAS_STILLS = false

  /** release 包不认演示的启动参数 */
  @Suppress("UNUSED_PARAMETER")
  fun launchId(intent: Intent?): String? = null

  @Suppress("UNUSED_PARAMETER")
  fun stillRes(thumb: String?): Int? = null

  @Suppress("UNUSED_PARAMETER")
  fun scene(id: String?): Scene = Scene()
}
