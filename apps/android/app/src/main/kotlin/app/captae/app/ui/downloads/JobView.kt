package app.captae.app.ui.downloads

import app.captae.app.core.CaptaeRuntime
import app.captae.app.model.DownloadItem
import app.captae.app.model.ErrorCode
import app.captae.app.model.FailAction
import app.captae.app.model.Job
import app.captae.app.model.JobState
import app.captae.app.model.Phase
import app.captae.app.model.Where
import app.captae.app.R
import app.captae.app.ui.parts.Str
import app.captae.app.model.mb
import app.captae.app.model.percent
import app.captae.app.model.speed
import app.captae.glass.controls.Step
import app.captae.glass.icons.Sym
import app.captae.app.ui.parts.Tone

// 下载页的纯逻辑：任务现在显示成哪种样子、步骤时间线、失败时给什么说明和按钮。
// 照桌面端 apps/desktop/src/pages/downloads/model.ts（viewOf、flowOf、stepsOf、failInfo），说法一个字不改；
// 手机上多出来的（「在电脑上下」）在这里加。界面（JobCard、JobDetailSheet）只管画。

/** 一行任务现在显示成哪种样子（桌面端 View，手机上用不到的录直播、选条目先不列） */
enum class JobView { Probe, Pick, Choose, Dl, Merge, Starting, Queue, Pause, Login, Verify, Fail, Done }

/** 同一组里的样子互换时不播状态块的进出（配方 c：带进度条的几种之间不播） */
fun JobView.group(): Int = when (this) {
  JobView.Dl, JobView.Merge, JobView.Pause, JobView.Queue, JobView.Starting -> 1
  JobView.Login, JobView.Verify, JobView.Fail -> 2
  else -> ordinal + 10
}

fun viewOf(j: Job): JobView = if (j.choose && j.state != JobState.Failed && j.state != JobState.Done) JobView.Choose else when (j.state) {
  JobState.Done -> JobView.Done
  JobState.Failed -> when (j.fail?.code?.action) {
    FailAction.Login -> JobView.Login
    FailAction.Verify -> JobView.Verify
    else -> JobView.Fail
  }
  JobState.Pause -> JobView.Pause
  JobState.Queue -> if (j.boost) JobView.Starting else JobView.Queue
  JobState.Run -> when (j.phase) {
    Phase.Probe -> JobView.Probe
    Phase.Pick -> JobView.Pick
    Phase.Merge, Phase.Post -> JobView.Merge
    else -> JobView.Dl
  }
}

/**
 别处给的站点名换成这边界面语言里的叫法。素材的来源、出错说明里的站点名是核心给的字，电脑上的素材和任务是那台电脑（或服务器）按它自己的语言给的：
 中文的电脑给「哔哩哔哩」，英文的手机上该显示 Bilibili（繁體是「嗶哩嗶哩」）。只有哔哩哔哩、抖音两家各语言叫法不一样，认它们的几种写法；别的原样。
 和 iOS 的 Site.known(named:) 同一个做法（1.0 第 5 阶段 E2，协调人转 E1 的提醒）。
 */
fun localSiteName(name: String): String = when (name.trim().lowercase()) {
  "哔哩哔哩", "嗶哩嗶哩", "bilibili", "b站", "b 站" -> Str.get(R.string.site_bilibili)
  "抖音", "douyin" -> Str.get(R.string.site_douyin)
  else -> name
}

/** 网站名字（桌面端 lib/detect.ts siteLabel 的手机版：认得的写名字，认不出写主机名） */
fun siteLabel(j: Job): String = when (j.plat?.lowercase()) {
  "youtube" -> "YouTube"
  "bilibili" -> Str.get(R.string.site_bilibili)
  "x" -> "X"
  "vimeo" -> "Vimeo"
  "douyin" -> Str.get(R.string.site_douyin)
  // 核心给抖音和 TikTok 的 plat 都是 tiktok（两家共用一个图标，crates/captae-core/src/detect.rs 的 PLAT）：是哪一家再看链接
  "tiktok" -> if ("douyin.com" in j.url.lowercase()) Str.get(R.string.site_douyin) else "TikTok"
  "instagram" -> "Instagram"
  else -> j.src.substringBefore('/').removePrefix("www.")
}

/** M3U8 清晰度说明：最高一档「最清晰」、最低一档「省流量」（桌面端 variantNote） */
fun variantNote(k: Int, n: Int): String = when {
  n <= 1 -> ""
  k == 0 -> Str.get(R.string.variant_best)
  k == n - 1 -> Str.get(R.string.variant_saver)
  k == 1 -> Str.get(R.string.variant_hd)
  else -> Str.get(R.string.variant_sd)
}

fun Job.variantName(): String = (vars.getOrNull(vIdx) ?: vars.firstOrNull())?.p ?: ""

/** 保存到哪（桌面端 saveDirOf 的手机版）：电脑上是「影片 › Captae」，手机上视频进相册、声音进 Music/Captae（MediaSaver） */
fun saveDirOf(item: DownloadItem): String = when (item.where) {
  Where.Computer -> Str.get(if (item.job.audio) R.string.dir_music else R.string.dir_movies)
  Where.Phone -> Str.get(if (item.job.audio) R.string.dir_music else R.string.dir_photos)
}

/** 下载下来是什么、最后存成什么（桌面端 formatPair）：M3U8 一律存成 MP4 */
fun formatTo(j: Job): String = when {
  j.eng == app.captae.app.model.Engine.Hls -> "MP4"
  "→" in j.fmt -> j.fmt.substringAfter("→").substringBefore(" · ").trim()
  else -> j.fmt.substringBefore(" · ").ifEmpty { "MP4" }
}

private class Flow(val names: List<String>, val subs: List<String?>, val at: Map<Phase, Int>)

private fun flowOf(item: DownloadItem): Flow {
  val j = item.job
  val dir = saveDirOf(item)
  return when (j.eng) {
    app.captae.app.model.Engine.Hls -> Flow(
      listOf(R.string.step_probe, R.string.step_pick_variant, R.string.step_download, R.string.step_merge_hls, R.string.step_library).map(Str::get),
      listOf(j.src.substringBefore('/'), j.variantName().ifEmpty { null }, null, Str.get(R.string.step_merge_hls_sub), dir),
      mapOf(Phase.Probe to 0, Phase.Pick to 1, Phase.Dl to 2, Phase.Merge to 3, Phase.Post to 3),
    )
    app.captae.app.model.Engine.YtDlp -> Flow(
      listOf(
        Str.get(R.string.step_probe),
        Str.get(R.string.step_pick_quality),
        Str.get(if (j.audio) R.string.step_download_audio else R.string.step_download_video),
        if (j.audio) Str.fmt(R.string.step_convert, formatTo(j)) else Str.get(R.string.step_merge_video),
        Str.get(R.string.step_library),
      ),
      listOf(siteLabel(j), if (j.untitled) null else j.fmt, null, null, dir),
      mapOf(Phase.Probe to 0, Phase.Pick to 1, Phase.Dl to 2, Phase.Merge to 3, Phase.Post to 3),
    )
    app.captae.app.model.Engine.Aria2 -> Flow(
      listOf(R.string.step_connect, R.string.step_download, R.string.step_verify, R.string.step_library).map(Str::get),
      listOf(j.src.substringBefore('/'), Str.get(R.string.step_resumable), null, dir),
      mapOf(Phase.Probe to 0, Phase.Pick to 0, Phase.Dl to 1, Phase.Merge to 2, Phase.Post to 2),
    )
  }
}

/** 步骤时间线（桌面端 stepsOf） */
fun stepsOf(item: DownloadItem, concurrency: Int = 3): List<Step> {
  val j = item.job
  val f = flowOf(item)
  val cur = if (j.state == JobState.Done) f.names.size else f.at[j.phase] ?: 0
  return f.names.mapIndexed { i, label ->
    var sub = f.subs[i]
    var st = when {
      i < cur -> Step.State.Done
      i == cur -> Step.State.Now
      else -> Step.State.Todo
    }
    if (i == cur) {
      when {
        j.state == JobState.Failed -> {
          st = Step.State.Err
          sub = j.fail?.message ?: j.err ?: Str.get(R.string.step_failed)
        }
        j.state == JobState.Queue -> sub = if (j.boost) Str.get(R.string.job_starting) else Str.fmt(R.string.step_queued, concurrency)
        j.state == JobState.Pause -> sub = Str.fmt(R.string.step_paused, mb(j.got))
        j.phase == Phase.Probe -> sub = Str.get(R.string.step_opening)
        j.phase == Phase.Pick -> sub = Str.fmt(R.string.step_pick_hint, j.variantName())
        j.phase == Phase.Merge || j.phase == Phase.Post -> sub = "${j.merge.toInt()}%"
        j.phase == Phase.Dl -> sub = if (j.size > 0) "${j.percent()} · ${speed(j.speed)}" else "${mb(j.got)} · ${speed(j.speed)}"
      }
    }
    Step(label, sub, st)
  }
}

/** 选清晰度的倒计时还剩几秒：真数据从 pickUntil 算（now 每秒变一次），演示数据直接给 */
fun pickLeftOf(item: DownloadItem, now: Long): Int =
  item.job.pickUntil?.let { ((it - now + 999) / 1000).toInt().coerceAtLeast(0) } ?: item.pickLeft

/** 「正在读取视频信息… 6.3s」的秒数：真数据从 probeAt 算 */
fun elapsedOf(item: DownloadItem, now: Long): String? =
  item.elapsed ?: item.job.probeAt?.let { String.format(java.util.Locale.ROOT, "%.1fs", (now - it).coerceAtLeast(0) / 1000.0) }

/** 出错状态行右边那颗按钮点了做什么。说明、按钮上的字、点了做什么都出自 [failInfo] 这一处，三样不会对不上 */
enum class FailAct {
  /** 再试一次（这台手机上的任务在这里重试，电脑 / 服务器上的让那一头重试） */
  Retry,
  /** 把这台手机上的这一条交给配对着的电脑 / 服务器下 */
  HandOver,
  /** 去配对（打开「管理设备」） */
  Pair,
  /** 打开设置（看 Captae Engine 的状态） */
  Settings,
  /** 在 App 里打开网站的登录页，登录好了重试 */
  Login,
  /** 在 App 里打开网页过人机验证，做完了重试 */
  Verify,
}

/**
 出错时的说明和下一步（桌面端 failInfo 的手机版）：15 个错误码各自一种，[action] 是按钮上的字，[act] 是点了做什么。
 分三种情况写：这台手机上的任务、配对着电脑 / 服务器时能交过去的、已经在电脑 / 服务器上的（手机上只能让它重试，登录、换位置都要去那一头做）。
 macName：这一条要用到的那台电脑 / 服务器的名字（没配对时为空）；server：它是不是自己部署的服务器（句子里说「电脑」还是「服务器」）。
 */
data class FailInfo(val title: String, val hint: String?, val tone: Tone, val sf: String, val action: String?, val act: FailAct? = null)

fun failInfo(item: DownloadItem, macName: String?, server: Boolean = false, noLogin: Boolean = CaptaeRuntime.noLogin): FailInfo {
  val j = item.job
  val f = j.fail
  val title = f?.message ?: j.err ?: Str.get(R.string.fail_generic)
  val site = f?.site?.let(::localSiteName) ?: siteLabel(j)
  val here = item.where == Where.Phone
  val retry = Str.get(R.string.job_retry)
  val err = Sym.exclamationmarkCircle
  // 这台手机上做不了、交给另一头：配对着就给「在电脑上下」，没配对就给「去配对」
  fun handOver(tone: Tone, sf: String, paired: String, unpaired: String) =
    if (macName != null) FailInfo(title, paired, tone, sf, Str.get(if (server) R.string.ctx_on_server else R.string.ctx_on_mac), FailAct.HandOver)
    else FailInfo(title, unpaired, tone, sf, Str.get(R.string.fail_pair_action), FailAct.Pair)
  return when (f?.code?.action) {
    // 这台手机上的：在 App 里登录、验证。电脑 / 服务器上的：要去那一头登录，这里只能重试
    FailAction.Login, FailAction.Verify ->
      if (!here) {
        val hint = when {
          server -> Str.get(R.string.fail_login_there_server)
          f.code.action == FailAction.Verify -> Str.get(R.string.fail_verify_there)
          else -> Str.fmt(R.string.fail_login_there, site)
        }
        FailInfo(title, hint, Tone.Warn, Sym.lock, retry, FailAct.Retry)
      } else if (noLogin) {
        // 这台手机上没有能用的 WebView，登录页打不开
        handOver(
          Tone.Warn, Sym.lock,
          paired = if (server) Str.get(R.string.fail_login_hand_server) else Str.fmt(R.string.fail_login_on_mac_hint, site, macName.orEmpty()),
          unpaired = Str.fmt(R.string.fail_login_pair_hint, site),
        )
      } else {
        val verify = f.code.action == FailAction.Verify
        FailInfo(
          title, Str.get(if (verify) R.string.fail_verify_hint else R.string.fail_login_hint), Tone.Warn, Sym.lock,
          Str.get(if (verify) R.string.fail_verify_action else R.string.login_sign_in), if (verify) FailAct.Verify else FailAct.Login,
        )
      }
    FailAction.None -> FailInfo(title, if (f.code == ErrorCode.Drm) Str.get(R.string.fail_drm_hint) else null, Tone.Err, Sym.xmarkCircle, null)
    FailAction.Retry -> FailInfo(
      title,
      when (f.code) {
        ErrorCode.Geo -> Str.get(R.string.fail_geo_hint)
        ErrorCode.Network -> Str.get(R.string.fail_network_hint)
        ErrorCode.Blocked -> Str.get(R.string.fail_blocked_hint)
        else -> null
      },
      Tone.Err,
      if (f.code == ErrorCode.Network) Sym.wifiSlash else err,
      retry,
      FailAct.Retry,
    )
    FailAction.AutoRetry -> FailInfo(title, Str.get(R.string.fail_rate_hint), Tone.Warn, Sym.clock, retry, FailAct.Retry)
    // 手机上存到哪是定死的（相册、音乐），没有「换保存位置」
    FailAction.ChangeDir -> FailInfo(
      title,
      Str.get(if (here) R.string.fail_disk_hint else if (server) R.string.fail_disk_there_server else R.string.fail_disk_there),
      Tone.Err, err, retry, FailAct.Retry,
    )
    // 完整版手机上的引擎和电脑上是同一个，交过去也读不了：剩下的办法是电脑上的浏览器插件
    FailAction.UseExtension -> FailInfo(title, if (!here && server) null else Str.get(R.string.fail_unsupported_hint), Tone.Err, err, null)
    FailAction.WaitLive -> FailInfo(
      title,
      f.startsAt?.let { Str.fmt(R.string.fail_live_upcoming_at, startTime(it)) } ?: Str.get(R.string.fail_live_upcoming_hint),
      Tone.Warn, Sym.clock, retry, FailAct.Retry,
    )
    // 录直播要在电脑上点「从现在开始录」，手机上没有这一步
    FailAction.RecordLive ->
      if (!here) FailInfo(title, Str.get(if (server) R.string.fail_live_there_server else R.string.fail_live_there), Tone.Warn, Sym.clock, null)
      else handOver(
        Tone.Warn, Sym.clock,
        paired = Str.get(if (server) R.string.fail_live_hand_server else R.string.fail_live_hand),
        unpaired = Str.get(R.string.fail_live_pair_hint),
      )
    FailAction.Repair ->
      if (here) FailInfo(title, Str.get(R.string.fail_tool_hint), Tone.Err, err, Str.get(R.string.fail_tool_action), FailAct.Settings)
      else FailInfo(title, Str.get(if (server) R.string.fail_tool_there_server else R.string.fail_tool_there), Tone.Err, err, retry, FailAct.Retry)
    // 认不出来的错：长按这一条能复制错误信息
    else -> FailInfo(title, Str.get(R.string.fail_unknown_hint), Tone.Err, err, retry, FailAct.Retry)
  }
}

/** 直播几点开始（毫秒时间戳）：今天的只写钟点，别的日子带上日期。跟系统的 12 / 24 小时制和语言走 */
private fun startTime(ms: Long): String {
  val date = java.util.Date(ms)
  val today = java.util.Calendar.getInstance()
  val day = java.util.Calendar.getInstance().apply { time = date }
  val sameDay = today.get(java.util.Calendar.YEAR) == day.get(java.util.Calendar.YEAR) && today.get(java.util.Calendar.DAY_OF_YEAR) == day.get(java.util.Calendar.DAY_OF_YEAR)
  val time = java.text.DateFormat.getTimeInstance(java.text.DateFormat.SHORT).format(date)
  return if (sameDay) time else java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM).format(date) + " " + time
}
