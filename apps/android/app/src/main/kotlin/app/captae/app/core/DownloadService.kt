package app.captae.app.core

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import app.captae.app.MainActivity
import app.captae.app.R
import app.captae.app.model.speed
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import uniffi.captae_mobile.MobileJob
import uniffi.captae_mobile.MobileJobState

/**
 下载时的前台服务（PLAN 5.4「后台」：dataSync）：切到后台、锁屏照样下。
 - 有任务在跑或排队时由 [CaptaeRuntime] 开起来；通知栏一条进度（正在下几个、速度、当前那条的百分比），能「全部暂停」。
 - 全部暂停了：前台身份放掉、通知留着（能划掉），上面一个「继续」；都下完 / 都没了：通知收起、服务停掉。
 - Android 15 起 dataSync 每天只给 6 小时（系统调 onTimeout）：停掉服务，通知里说清楚「今天的后台时间用完了，打开 Captae 会接着下」；
   额度用完时再进前台会被系统拒绝（[goForeground]），也是同一句话。打开 App（回到前台）额度就恢复，[MainActivity] 回到前台时再开一次。
   这句话只在真是额度用完时发：App 在后台时系统不让开前台服务（Android 12 起）是另一回事，见 [start]。
 - 进程被系统回收以后，点通知上的「继续」会把进程和这个服务重新拉起来，这时核心还在后台线程上建：
   点的那一下、看任务都要等它建好（[CaptaeRuntime.awaitReady]），不然「继续」落空，通知还被当成「没有任务」收掉。
 */
class DownloadService : Service() {
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
  private var watcher: Job? = null
  /** 通知上的按钮点的那一下（等核心建好再做）。[watch] 排在它后面看任务 */
  private var acting: Job? = null
  private var foreground = false

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    // 先马上进前台（startForegroundService 之后 5 秒内必须调），内容等下面的循环刷新
    if (!foreground) {
      if (!goForeground(build(CaptaeRuntime.jobs.value.values.toList()))) {
        stopSelf()
        return START_NOT_STICKY
      }
    }
    // 「全部暂停」「继续」：等核心建好再做（进程刚被拉起来时它还没好，直接调是落空的）。连着点了两下就一个接一个做
    val action = intent?.action
    if (action == ACTION_PAUSE || action == ACTION_RESUME) {
      val before = acting
      acting = scope.launch {
        before?.join()
        if (!CaptaeRuntime.awaitReady()) return@launch
        if (action == ACTION_PAUSE) CaptaeRuntime.pauseAll() else CaptaeRuntime.resumeAll()
      }
    }
    if (watcher == null) watcher = scope.launch { watch() }
    return START_NOT_STICKY
  }

  private fun goForeground(n: Notification): Boolean = try {
    val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
    ServiceCompat.startForeground(this, NOTIFY_ID, n, type)
    foreground = true
    true
  } catch (e: Exception) {
    // 服务已经起来了、进前台却被拒：Android 15 起是 dataSync 一天 6 小时的额度用完了（ForegroundServiceStartNotAllowedException），
    // 这时发「今天的后台下载时间用完了」。更早的系统没有这个额度，那句话不成立，只记一笔
    Log.w(TAG, "进不了前台", e)
    if (Build.VERSION.SDK_INT >= 35) quotaNotice(this)
    false
  }

  /**
   跟着任务刷新通知。核心 250 毫秒推一次进度（几个任务一起下时更密），通知不用这么勤，系统对同一个 App 更新通知也有速度上限
   （每秒五次上下，超了的那一次直接丢掉）：
   - 进度最快一秒发一次（[PROGRESS_GAP]）。还没到一秒时等着，这期间来了更新的就换成更新的再等剩下的时间，
     所以最后一次的内容一定发得出去；
   - 状态变了（开始下、全部暂停、都没了）不受这一秒管，马上发。原来每来一次进度就发一次，超了上限时被丢掉的可能正好是「已暂停」那一次，
     通知就停在「正在下」上；
   - 「都不在下了」先等一小会儿再认（[SETTLE]）：核心的事件是一个个异步来的，点了「继续」以后任务要过一下才变成在跑。
     这期间来了新的状态，[collectLatest] 会把等着的这一段打断、按新的算。
   */
  private suspend fun watch() {
    // 核心还没建好时任务表是空的：等它，不把「还没好」当成「没有任务」
    if (!CaptaeRuntime.awaitReady()) {
      // 核心建不起来：没有可下的，收掉
      ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
      foreground = false
      stopSelf()
      return
    }
    // 这一次是点通知上的按钮拉起来的：先让那一下做完再看
    acting?.join()
    var progressAt = 0L
    var showingProgress = false
    CaptaeRuntime.jobs.collectLatest { m ->
      val list = m.values.toList()
      val active = list.any { it.state == MobileJobState.RUNNING || it.state == MobileJobState.QUEUED }
      val paused = list.count { it.state == MobileJobState.PAUSED }
      val nm = NotificationManagerCompat.from(this)
      if (active) {
        if (showingProgress) delay((progressAt + PROGRESS_GAP - SystemClock.elapsedRealtime()).coerceAtLeast(0))
        if (!foreground) goForeground(build(list)) else notify(nm, build(list))
        showingProgress = true
        progressAt = SystemClock.elapsedRealtime()
        return@collectLatest
      }
      delay(SETTLE)
      showingProgress = false
      if (paused > 0) {
        // 全部暂停：放掉前台身份，通知留着，能划掉，点「继续」再开回来
        if (foreground) { ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_DETACH); foreground = false }
        notify(nm, buildPaused(paused))
      } else {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        foreground = false
        nm.cancel(NOTIFY_ID)
      }
      stopSelf()
    }
  }

  private fun notify(nm: NotificationManagerCompat, n: Notification) {
    if (Build.VERSION.SDK_INT < 33 || ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) {
      nm.notify(NOTIFY_ID, n)
    }
  }

  private fun openApp(): PendingIntent = PendingIntent.getActivity(
    this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
  )

  private fun build(list: List<MobileJob>): Notification {
    ensureChannel(this)
    val running = list.filter { it.state == MobileJobState.RUNNING && it.phase != "pick" }
    val withSize = running.filter { it.totalBytes > 0u }
    val got = withSize.sumOf { it.gotBytes.toDouble() }
    val total = withSize.sumOf { it.totalBytes.toDouble() }
    val pct = if (total > 0) (got / total * 100).toInt().coerceIn(0, 100) else 0
    val speedMb = running.sumOf { it.speed.toDouble() } / 1_000_000
    val cur = running.firstOrNull { it.phase == "dl" && it.totalBytes > 0u } ?: running.firstOrNull() ?: list.firstOrNull { it.state == MobileJobState.QUEUED }
    val queued = list.count { it.state == MobileJobState.QUEUED }
    val title = when {
      running.isNotEmpty() -> resources.getQuantityString(R.plurals.bar_running, running.size, running.size, speed(speedMb))
      queued > 0 -> getString(R.string.notify_queued, queued)
      // 一个在跑、在排队的都没有：刚被通知上的「继续」拉起来、核心还没建好的那一小会儿。不写「排队中 · 0 个」
      else -> getString(R.string.job_starting)
    }
    val text = cur?.let { if (it.untitled) getString(R.string.job_reading_a11y) else it.title }.orEmpty()
    val pause = PendingIntent.getService(this, 1, Intent(this, DownloadService::class.java).setAction(ACTION_PAUSE), PendingIntent.FLAG_IMMUTABLE)
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_launcher_monochrome)
      .setContentTitle(title)
      .setContentText(text)
      .setSubText(if (total > 0) "$pct%" else null)
      .setProgress(100, pct, total <= 0)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setSilent(true)
      .setCategory(NotificationCompat.CATEGORY_PROGRESS)
      .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
      .setContentIntent(openApp())
      .addAction(0, getString(R.string.pause_all), pause)
      .build()
  }

  private fun buildPaused(n: Int): Notification {
    ensureChannel(this)
    val resume = PendingIntent.getForegroundService(this, 2, Intent(this, DownloadService::class.java).setAction(ACTION_RESUME), PendingIntent.FLAG_IMMUTABLE)
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_launcher_monochrome)
      .setContentTitle(getString(R.string.bar_paused, n))
      .setOngoing(false)
      .setSilent(true)
      .setContentIntent(openApp())
      .addAction(0, getString(R.string.resume_all), resume)
      .build()
  }

  /** Android 15：dataSync 一天 6 小时用完了。系统要求几秒内停掉 */
  override fun onTimeout(startId: Int, fgsType: Int) {
    Log.w(TAG, "dataSync 额度用完了")
    quotaNotice(this)
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    foreground = false
    stopSelf()
  }

  override fun onDestroy() {
    scope.cancel()
    super.onDestroy()
  }

  companion object {
    private const val TAG = "CaptaeService"
    private const val CHANNEL = "downloads"
    private const val NOTIFY_ID = 1
    private const val QUOTA_ID = 2
    /** 进度通知两次之间最少隔多久（毫秒） */
    private const val PROGRESS_GAP = 1000L
    /** 「都不在下了」等多久再认（毫秒） */
    private const val SETTLE = 400L
    const val ACTION_PAUSE = "app.captae.PAUSE_ALL"
    const val ACTION_RESUME = "app.captae.RESUME_ALL"

    fun ensureChannel(c: Context) {
      val nm = c.getSystemService(NotificationManager::class.java)
      if (nm.getNotificationChannel(CHANNEL) == null) {
        nm.createNotificationChannel(NotificationChannel(CHANNEL, c.getString(R.string.notify_channel), NotificationManager.IMPORTANCE_LOW).apply { setShowBadge(false) })
      }
    }

    /**
     开前台服务。App 在前台、或者从通知的按钮点进来时才开得了；Android 12 起 App 在后台时系统不让开，这里会抛错。
     遇得到的情形：限流的任务等 15 / 45 分钟自动重试，这期间没有在下的、服务已经收了，到点时 App 在后台。
     这时只记一笔、不发通知：原来发的是「今天的后台下载时间用完了」，那是额度用完的说法（额度用完是服务起来以后进前台时被拒，
     见 [goForeground]），用在这里不对。任务照样在跑（进程活着的话），回到前台时 [startIfActive] 会把服务再开起来
     */
    fun start(c: Context) {
      try {
        ContextCompat.startForegroundService(c, Intent(c, DownloadService::class.java))
      } catch (e: Exception) {
        Log.w(TAG, "开不了前台服务（App 在后台）", e)
      }
    }

    /** 回到前台时：还有任务在跑就再开一次（被额度停掉以后，回到前台额度恢复） */
    fun startIfActive(c: Context) {
      val active = CaptaeRuntime.jobs.value.values.any { it.state == MobileJobState.RUNNING || it.state == MobileJobState.QUEUED }
      if (active) start(c)
      NotificationManagerCompat.from(c).cancel(QUOTA_ID)
    }

    /** 「今天的后台下载时间用完了」 */
    fun quotaNotice(c: Context) {
      ensureChannel(c)
      if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
      val open = PendingIntent.getActivity(c, 3, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
      val n = NotificationCompat.Builder(c, CHANNEL)
        .setSmallIcon(R.drawable.ic_launcher_monochrome)
        .setContentTitle(c.getString(R.string.notify_quota_title))
        .setContentText(c.getString(R.string.notify_quota_text))
        .setStyle(NotificationCompat.BigTextStyle().bigText(c.getString(R.string.notify_quota_text)))
        .setContentIntent(open)
        .setAutoCancel(true)
        .build()
      NotificationManagerCompat.from(c).notify(QUOTA_ID, n)
    }
  }
}
