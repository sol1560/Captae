package app.captae.app.core

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.provider.Settings
import android.util.Log
import app.captae.app.model.Asset
import app.captae.app.model.Cue
import app.captae.app.model.CueHit
import app.captae.app.model.FrameHit
import app.captae.app.model.Category
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import uniffi.captae_mobile.Capability
import uniffi.captae_mobile.DeviceJob
import uniffi.captae_mobile.DeviceStatus
import uniffi.captae_mobile.DiscoveredService
import uniffi.captae_mobile.JobGroup
import uniffi.captae_mobile.LibraryQuery
import uniffi.captae_mobile.MobileCore
import uniffi.captae_mobile.MobileDevice
import uniffi.captae_mobile.NearbyComputer
import uniffi.captae_mobile.PendingTask
import uniffi.captae_mobile.RemoteEditListener
import uniffi.captae_mobile.RemoteExport
import uniffi.captae_mobile.RemoteHub
import uniffi.captae_mobile.RemoteListener
import uniffi.captae_mobile.RemoteOptions
import uniffi.captae_mobile.SaveProgress
import uniffi.captae_mobile.SaveState
import uniffi.captae_mobile.SendOptions
import uniffi.captae_mobile.SendResult
import java.io.File
import java.util.concurrent.Executors

/**
 遥控电脑（crates/captae-mobile/REMOTE.md）：captae-mobile 的 RemoteHub 和 App 这边要做的事。
 - 令牌存 Android Keystore（[KeystoreStore]）；
 - App 在前台时 `setActive(true)` 并用 NSD 找 `_captae._tcp`（解析好交给 `discovered`，丢了 `lost`），到后台 `setActive(false)`、停止发现；
 - 事件进来以后重新取 `devices` / `mergedJobs` / `nearby` / `pending` / `saves`，放进 StateFlow 给界面（任务进度 250 毫秒一次，合并刷新）；
 - 存到手机下完：交给 [MediaSaver] 存进相册 / 音乐；
 - 1.0（REMOTE.md 第 13 节）：每台电脑会什么（[can]）。电脑端太旧（0.5.0，不报能力）时 1.0 的入口都不出现，不是点了再报错；
   能力变了（刚连上问到、电脑端升级了）[capsTick] 加一，界面跟着重画。
 */
object RemoteRuntime {
  private const val TAG = "CaptaeRemote"
  private const val SERVICE = "_captae._tcp."

  private lateinit var app: Context
  var hub: RemoteHub? = null
    private set
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

  private val _devices = MutableStateFlow<List<MobileDevice>>(emptyList())
  /** 配对过的电脑（不含这台手机） */
  val computers: StateFlow<List<MobileDevice>> = _devices.asStateFlow()

  private val _groups = MutableStateFlow<List<JobGroup>>(emptyList())
  /** 每台电脑上的任务 + 等它上线的（mergedJobs，不含这台手机那一组：手机的任务走本机核心的事件） */
  val groups: StateFlow<List<JobGroup>> = _groups.asStateFlow()

  private val _nearby = MutableStateFlow<List<NearbyComputer>>(emptyList())
  val nearby: StateFlow<List<NearbyComputer>> = _nearby.asStateFlow()

  private val _pending = MutableStateFlow<List<PendingTask>>(emptyList())
  val pending: StateFlow<List<PendingTask>> = _pending.asStateFlow()

  private val _saves = MutableStateFlow<Map<Pair<String, Long>, SaveProgress>>(emptyMap())
  /** 存到手机：按（电脑、素材 id） */
  val saves: StateFlow<Map<Pair<String, Long>, SaveProgress>> = _saves.asStateFlow()

  private val _libraryTick = MutableStateFlow(0)
  /** 电脑的素材库变了 */
  val libraryTick: StateFlow<Int> = _libraryTick.asStateFlow()

  private val _capsTick = MutableStateFlow(0)
  /** 哪台电脑会什么变了（界面读了它再调 [can]，就会跟着重画） */
  val capsTick: StateFlow<Int> = _capsTick.asStateFlow()

  /**
   这台电脑会不会这件事（最近一次连上时问到的，记在 computers.json 里，离线时也答得出；不联网）。
   界面上每个 1.0 的入口都先问它：不会的不出现，RemoteHub 那头也不会把请求发出去
   */
  fun can(device: String?, capability: Capability): Boolean =
    device != null && runCatching { hub?.hasCapability(device, capability) }.getOrNull() == true

  /** 电脑上一条素材的逐句字幕。电脑不会（太旧）、不在线、没有字幕都是空的；null = 这次没问成，下次再问 */
  suspend fun cues(device: String, id: Long): List<Cue>? {
    if (!can(device, Capability.CUES)) return emptyList()
    val h = hub ?: return null
    return runCatching { h.remoteCues(device, id, null).cues.map { Cue(it.start, it.end, it.text) } }.getOrNull()
  }

  /** 这台电脑素材库的分类。电脑不会分类就是空的；null = 没问成 */
  suspend fun categories(device: String): List<Category>? {
    if (!can(device, Capability.CATEGORIES)) return emptyList()
    val h = hub ?: return null
    return runCatching { h.remoteCategories(device).items.map { Category(it.id, it.name, it.count.toInt()) } }.getOrNull()
  }

  /** 搜电脑那一半的结果：素材库里标题对得上的、台词（哪一句、第几秒）、画面相近的（第几秒） */
  data class Found(val assets: List<Asset> = emptyList(), val cues: List<CueHit> = emptyList(), val frames: List<FrameHit> = emptyList())

  /**
   搜电脑那一半（照 iOS 的 `searchRemote`）：手机不建索引，标题、台词、画面都交给电脑去搜。[devices] 是在线的那几台。
   台词、画面只问会的电脑（[can]）：电脑端太旧时这两样就没有，也不会发一个注定被拒的请求。某一样没搜成不影响别的
   */
  suspend fun search(query: String, devices: List<String>): Found {
    val h = hub ?: return Found()
    val assets = mutableListOf<Asset>()
    val cues = mutableListOf<CueHit>()
    val frames = mutableListOf<FrameHit>()
    for (d in devices) {
      runCatching { h.remoteLibrary(d, LibraryQuery(kind = null, search = query, limit = 30u, offset = 0u)) }.getOrNull()
        ?.let { page -> assets += page.items.map { it.toAsset(remote = true).copy(device = d) } }
      if (can(d, Capability.CUES_SEARCH)) runCatching { h.remoteCuesSearch(d, query, null, 3u) }.getOrNull()?.let { r ->
        for (g in r.groups) {
          val a = g.asset.toAsset(remote = true).copy(device = d)
          cues += g.lines.map { CueHit(a, Cue(it.start, it.end, it.text)) }
        }
      }
      if (can(d, Capability.FRAMES_SEARCH)) runCatching { h.remoteFramesSearch(d, query, null) }.getOrNull()?.let { r ->
        for (g in r.groups) {
          val a = g.asset.toAsset(remote = true).copy(device = d)
          frames += g.hits.map { FrameHit(a, it.at) }
        }
      }
    }
    return Found(assets, cues, frames)
  }

  /** 电脑上一条素材的封面（缓存过的直接给路径）；没有封面、没取到是 null */
  suspend fun thumbnail(device: String, id: Long): String? = runCatching { hub?.remoteThumbnail(device, id, false) }.getOrNull()

  /**
   画面命中的那一帧：时间轴一秒一级里离这一秒最近的那张小图（缓存在手机上，回来的是路径）。
   电脑不会取时间轴的小图、片尾以后没有画面都是 null，界面上垫着封面
   */
  suspend fun frame(device: String, asset: Asset, at: Double): String? {
    if (!can(device, Capability.TIMELINE)) return null
    return runCatching { hub?.remoteFrame(device, asset.id, asset.bytes.coerceAtLeast(0).toULong(), 1000u, at.coerceAtLeast(0.0).toLong().toULong(), null) }.getOrNull()
  }

  /** 一条只提示一次的话（「已发到 Sol 的 MacBook Pro」） */
  val toast = MutableStateFlow<String?>(null)

  private val refresh = Channel<Unit>(Channel.CONFLATED)

  fun start(context: Context, core: MobileCore) {
    app = context.applicationContext
    try {
      val h = RemoteHub(core, RemoteOptions(phoneName = phoneName(app), cacheDir = app.cacheDir.path), KeystoreStore(app))
      h.setListener(Listener)
      h.setEditListener(EditListener)
      hub = h
      reloadAll()
      // 事件很密（进度每 250 毫秒），合并成最多 4 次 / 秒的刷新
      scope.launch {
        for (u in refresh) {
          reloadJobs()
          delay(250)
        }
      }
      Log.i(TAG, "RemoteHub 已建，配对过 ${_devices.value.size} 台")
    } catch (e: Throwable) {
      Log.e(TAG, "RemoteHub 建不起来", e)
    }
  }

  /** 这台手机在电脑上显示的名字：系统设置里的设备名，没有就用型号 */
  fun phoneName(c: Context): String =
    Settings.Global.getString(c.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() } ?: Build.MODEL

  private fun reloadAll() {
    val h = hub ?: return
    _devices.value = h.devices().filter { !it.local }
    _nearby.value = h.nearby()
    _pending.value = h.pending()
    _saves.value = h.saves().associateBy { it.device to it.assetId }
    reloadJobs()
  }

  private fun reloadJobs() {
    val h = hub ?: return
    _groups.value = runCatching { h.mergedJobs(null, null).filter { !it.device.local } }.getOrDefault(emptyList())
  }

  private object Listener : RemoteListener {
    override fun onJob(job: DeviceJob) { refresh.trySend(Unit) }
    override fun onRemoved(device: String, id: ULong) { refresh.trySend(Unit) }
    override fun onFinished(device: String, id: ULong, title: String, assetId: Long?) { refresh.trySend(Unit); _libraryTick.update { it + 1 } }
    override fun onLibrary(device: String) { _libraryTick.update { it + 1 } }
    override fun onResync(device: String) { refresh.trySend(Unit) }
    override fun onDevice(device: MobileDevice) {
      _devices.update { l -> if (l.any { it.id == device.id }) l.map { if (it.id == device.id) device else it } else l }
      refresh.trySend(Unit)
    }
    override fun onDevices() { reloadAll() }
    override fun onPending() { _pending.value = hub?.pending().orEmpty(); refresh.trySend(Unit) }
    override fun onPendingSent(task: PendingTask, job: DeviceJob) {
      _pending.value = hub?.pending().orEmpty()
      refresh.trySend(Unit)
    }
    override fun onSave(save: SaveProgress) {
      _saves.update { it + ((save.device to save.assetId) to save) }
      // 下完：核心已经把文件导入了手机素材库（localAssetId，M2b.md 9.3），照本机下完的做法存进相册 / 音乐、取封面；
      // 没导入成（localAssetId 为空）就只存进系统
      if (save.state == SaveState.DONE) scope.launch {
        val local = save.localAssetId
        val c = CaptaeRuntime.coreOrNull
        if (local != null && c != null) MediaSaver.save(c, local, null, remoteKey = "remote:${save.device}:${save.assetId}") else MediaSaver.saveRemote(save)
        CaptaeRuntime.notifyLibrary()
      }
    }
    override fun onSavesRestored(saves: List<SaveProgress>) {
      // App 重开后找回上次没存完的：进度条显示回去，电脑连上会自动接着下（REMOTE.md 第 8 节）
      _saves.update { m -> m + saves.associateBy { it.device to it.assetId } }
    }
  }

  /** 1.0 加的事件。Android 这一版没有剪辑页、不从手机发起导出，导出的进度用不上 */
  private object EditListener : RemoteEditListener {
    override fun onExport(export: RemoteExport) {}
    override fun onCapabilities(device: String) { _capsTick.update { it + 1 } }
  }

  // ------------------------------------------------------------------ 前台 / 后台

  private var nsd: NsdManager? = null
  @Volatile private var discovery: NsdManager.DiscoveryListener? = null
  private var lock: WifiManager.MulticastLock? = null
  private val resolver = Executors.newSingleThreadExecutor()

  /** App 回到前台：连上配对过的电脑、开始找附近的电脑 */
  fun foreground() {
    val h = hub ?: return
    scope.launch { h.setActive(true) }
    startDiscovery()
  }

  /** 到后台：全部断开（没有服务器就没有推送），停止找 */
  fun background() {
    val h = hub ?: return
    scope.launch { h.setActive(false) }
    stopDiscovery()
  }

  private fun startDiscovery() {
    if (discovery != null) return
    val m = app.getSystemService(NsdManager::class.java) ?: return
    nsd = m
    // 有的机型不拿 MulticastLock 收不到组播
    lock = app.getSystemService(WifiManager::class.java)?.createMulticastLock("captae-nsd")?.apply { setReferenceCounted(false); runCatching { acquire() } }
    val l = object : NsdManager.DiscoveryListener {
      override fun onDiscoveryStarted(serviceType: String) {}
      override fun onDiscoveryStopped(serviceType: String) {}
      override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) { Log.w(TAG, "NSD 开始失败 $errorCode"); discovery = null }
      override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
      override fun onServiceFound(info: NsdServiceInfo) { resolve(m, info) }
      override fun onServiceLost(info: NsdServiceInfo) {
        synchronized(resolveQueue) { resolveQueue.removeAll { it.info.serviceName == info.serviceName } }
        scope.launch { hub?.lost(info.serviceName); _nearby.value = hub?.nearby().orEmpty() }
      }
    }
    discovery = l
    runCatching { m.discoverServices(SERVICE, NsdManager.PROTOCOL_DNS_SD, l) }.onFailure { Log.w(TAG, "NSD 不可用", it); discovery = null }
  }

  private fun resolve(m: NsdManager, info: NsdServiceInfo) {
    val done: (NsdServiceInfo) -> Unit = { r ->
      val hosts = if (Build.VERSION.SDK_INT >= 34) r.hostAddresses.mapNotNull { it.hostAddress?.substringBefore('%') } else listOfNotNull(@Suppress("DEPRECATION") r.host?.hostAddress?.substringBefore('%'))
      val txt = r.attributes.mapValues { (_, v) -> v?.toString(Charsets.UTF_8).orEmpty() }
      scope.launch {
        hub?.discovered(DiscoveredService(name = r.serviceName, hosts = hosts, port = r.port.toUShort(), txt = txt))
        _nearby.value = hub?.nearby().orEmpty()
      }
    }
    if (Build.VERSION.SDK_INT >= 34) {
      runCatching {
        m.registerServiceInfoCallback(info, resolver, object : NsdManager.ServiceInfoCallback {
          override fun onServiceInfoCallbackRegistrationFailed(errorCode: Int) {}
          override fun onServiceUpdated(serviceInfo: NsdServiceInfo) {
            done(serviceInfo)
            runCatching { m.unregisterServiceInfoCallback(this) }
          }
          override fun onServiceLost() {}
          override fun onServiceInfoCallbackUnregistered() {}
        })
      }
    } else {
      // Android 13 及以下：旧的 resolveService 一次只能解析一个，上一个没完时再调会失败（FAILURE_ALREADY_ACTIVE）。
      // 同时发现两台电脑时原来是两个一起调、失败了不管，第二台就一直解析不出来、「附近的电脑」里没有它。改成排队一个个来
      synchronized(resolveQueue) { resolveQueue.addLast(PendingResolve(info, done, tries = 0)) }
      resolveNext(m)
    }
  }

  /** 排队等着解析的一台（Android 13 及以下）：tries 是已经失败过几次 */
  private class PendingResolve(val info: NsdServiceInfo, val done: (NsdServiceInfo) -> Unit, val tries: Int)

  private val resolveQueue = ArrayDeque<PendingResolve>()
  /** 有一个正在解析（没回调之前不发下一个）。读写都在 resolveQueue 的锁里 */
  private var resolving = false

  /** 队列里的下一个拿去解析。成功、失败的回调里再叫它，一个接一个；失败的隔一会儿排回队尾，最多再试两次 */
  private fun resolveNext(m: NsdManager) {
    val next = synchronized(resolveQueue) {
      if (resolving) return
      resolveQueue.removeFirstOrNull()?.also { resolving = true }
    } ?: return
    // 这一次解析只收尾一次：成功、失败的回调和下面的保险谁先到算谁的
    val settled = java.util.concurrent.atomic.AtomicBoolean(false)
    val finished = {
      synchronized(resolveQueue) { resolving = false }
      resolveNext(m)
    }
    // 保险：系统一直不回调（没见过，但真遇到的话 resolving 放不开，之后发现的电脑都解析不了）。等够久就当这一次没成，轮到下一个
    scope.launch {
      delay(RESOLVE_TIMEOUT)
      if (settled.compareAndSet(false, true)) {
        Log.w(TAG, "NSD 解析一直没有回音：${next.info.serviceName}")
        finished()
      }
    }
    try {
      // 每次一个新的监听：系统不许同一个监听同时用在两次解析上
      @Suppress("DEPRECATION")
      m.resolveService(next.info, object : NsdManager.ResolveListener {
        override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {
          if (!settled.compareAndSet(false, true)) return
          Log.w(TAG, "NSD 解析失败 $errorCode（第 ${next.tries + 1} 次）：${next.info.serviceName}")
          scope.launch {
            delay(300L * (next.tries + 1))
            // 这期间停止发现了（到后台）就不再排回去
            if (next.tries < RESOLVE_RETRIES && discovery != null) synchronized(resolveQueue) { resolveQueue.addLast(PendingResolve(next.info, next.done, next.tries + 1)) }
            finished()
          }
        }
        override fun onServiceResolved(serviceInfo: NsdServiceInfo) {
          // 过了保险的时间才回来的结果照样收下，只是不再收尾第二次
          next.done(serviceInfo)
          if (settled.compareAndSet(false, true)) finished()
        }
      })
    } catch (e: Exception) {
      Log.w(TAG, "NSD 解析调不起来：${next.info.serviceName}", e)
      if (settled.compareAndSet(false, true)) finished()
    }
  }

  /** 解析失败以后最多再试几次 */
  private const val RESOLVE_RETRIES = 2
  /** 一次解析等多久没有回音就不等了（毫秒） */
  private const val RESOLVE_TIMEOUT = 10_000L

  private fun stopDiscovery() {
    discovery?.let { l -> runCatching { nsd?.stopServiceDiscovery(l) } }
    discovery = null
    // 还在排队的不用解析了；正在解析的那一个让它自己回调完（回调里会把 resolving 放开）
    synchronized(resolveQueue) { resolveQueue.clear() }
    runCatching { lock?.release() }
  }

  // ------------------------------------------------------------------ 操作

  /** 发到电脑：在线就发，连不上进「等电脑上线」。返回给人看的一句话（失败时）；成功返回 null */
  suspend fun send(device: String, o: SendOptions): SendResult = hub!!.send(device, o)

  /** 存到手机：下到 App 自己的目录（重开后还在，能续传），下完 [MediaSaver.saveRemote] 存进系统 */
  fun saveToPhone(device: String, assetId: Long, fileName: String): SaveProgress? {
    val h = hub ?: return null
    // 每条素材一个目录：文件名保持电脑上的原名（存进相册时就是这个名字）
    val dir = File(app.filesDir, "remote-saves/${device.take(16)}/$assetId").apply { mkdirs() }
    val safe = fileName.replace(Regex("""[\\/:*?"<>|]"""), "_").ifBlank { "$assetId" }
    return runCatching { h.saveToPhone(device, assetId, File(dir, safe).path) }
      .onFailure { Log.w(TAG, "存到手机失败", it) }
      .getOrNull()?.also { s -> _saves.update { it + ((s.device to s.assetId) to s) } }
  }

  fun cancelSave(id: ULong) { runCatching { hub?.cancelSave(id) }.getOrNull()?.let { s -> _saves.update { it + ((s.device to s.assetId) to s) } } }

  /** 在手机上改电脑的名字（空 = 用电脑自己报的） */
  fun rename(device: String, name: String) { runCatching { hub?.rename(device, name) }; reloadAll() }

  fun remove(device: String) { runCatching { hub?.remove(device) }; reloadAll() }

  fun online(d: MobileDevice) = d.status == DeviceStatus.ONLINE
}
