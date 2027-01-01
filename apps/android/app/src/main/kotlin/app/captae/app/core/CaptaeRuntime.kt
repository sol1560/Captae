package app.captae.app.core

import android.content.Context
import android.os.Build
import android.util.Log
import app.captae.core.CaptaeTls
import app.captae.app.BuildConfig
import app.captae.app.R
import app.captae.engine.CaptaeEngine
import app.captae.app.model.Cue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.captae_mobile.AddOptions
import uniffi.captae_mobile.CancelToken
import uniffi.captae_mobile.CoreListener
import uniffi.captae_mobile.InitOptions
import uniffi.captae_mobile.LibraryPage
import uniffi.captae_mobile.LibraryQuery
import uniffi.captae_mobile.LoginPage
import uniffi.captae_mobile.LoginSite
import uniffi.captae_mobile.MobileAction
import uniffi.captae_mobile.MobileAsset
import uniffi.captae_mobile.MobileCore
import uniffi.captae_mobile.MobileException
import uniffi.captae_mobile.MobileFailure
import uniffi.captae_mobile.MobileInfo
import uniffi.captae_mobile.MobileJob
import uniffi.captae_mobile.MobileJobState
import uniffi.captae_mobile.MobileProbe
import uniffi.captae_mobile.MobileSettings
import uniffi.captae_mobile.Platform
import java.io.File

/**
 App 里唯一的 Rust 核心（captae-mobile 的 MobileCore）和它的状态。Application 一启动就建（[init]），界面、前台服务、分享面板都从这里拿。
 - 启动顺序（work/mobile/M1.md 第 3 节）：先 `CaptaeTls.init`（Rust 用系统证书校验），再建 MobileCore（平台 android、系统语言、原生库目录）。
 - 任务：`jobs` 是全部任务的快照（Rust 的回调在后台线程上来，这里只改 StateFlow，界面自己收集）。
 - 下完：把文件存进 MediaStore（[MediaSaver]），存好再通知素材库刷新。
 - 有任务在跑或排队时开前台服务（[DownloadService]），都停了它自己收起。
 */
object CaptaeRuntime {
  private const val TAG = "Captae"
  /** Rust 用系统证书校验（CaptaeTls.init）。2026-11-25 核心升级到 rustls-platform-verifier 0.7.1（Android 部分 0.2.0）后打开，见 start() 里的说明 */
  private const val USE_PLATFORM_TLS = true

  private lateinit var app: Context
  private var core: MobileCore? = null
  /** 给遥控（存到手机下完以后存进系统）用 */
  internal val coreOrNull: MobileCore? get() = core

  /** 素材库从外面变了（存到手机下完、存进系统）：让界面重查 */
  fun notifyLibrary() { _libraryVersion.update { it + 1 } }

  private val _initError = MutableStateFlow<String?>(null)
  /** 建核心失败时的原因（界面上能看到，不闪退） */
  val initError: String? get() = _initError.value

  val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

  private val _jobs = MutableStateFlow<Map<ULong, MobileJob>>(emptyMap())
  /** 全部任务，按 id */
  val jobs: StateFlow<Map<ULong, MobileJob>> = _jobs.asStateFlow()

  private val _libraryVersion = MutableStateFlow(0)
  /** 素材库变了就加一（界面据此重新查） */
  val libraryVersion: StateFlow<Int> = _libraryVersion.asStateFlow()

  private val _settings = MutableStateFlow<MobileSettings?>(null)
  val settings: StateFlow<MobileSettings?> = _settings.asStateFlow()

  /** 只提示一次的事（标题、说法），界面拿去弹一下就清掉 */
  private val _notice = MutableStateFlow<Pair<String, String>?>(null)
  val notice: StateFlow<Pair<String, String>?> = _notice.asStateFlow()
  fun clearNotice() { _notice.value = null }

  val ready: Boolean get() = core != null

  private val _ready = MutableStateFlow(false)
  /** 引擎准备好、核心建好了（第一次打开要解压引擎，约一两秒） */
  val readyFlow: StateFlow<Boolean> = _ready.asStateFlow()

  /**
   等核心建好再往下走。核心是进程起来以后在后台线程上建的（平常几百毫秒；第一次打开、App 更新后要解压引擎，约一两秒），
   这期间 [jobs] 是空的、[probe] / [add] 都用不了：进程被系统回收后点通知上的「继续」、冷启动时从别的 App 分享进来，都赶在它前面。
   建好了回 true（这时任务表也已经读进来）；建不起来回 false，原因在 [initError]。
   */
  suspend fun awaitReady(): Boolean {
    if (!_ready.value) combine(_ready, _initError) { ok, err -> ok || err != null }.first { it }
    return _ready.value
  }

  /** 引擎的版本（设置 › 关于） */
  var engine: CaptaeEngine.Info? = null
    private set

  /** 核心库现在用的语言（建的时候给的；系统语言换了见 [syncLanguage]） */
  @Volatile private var language: String? = null

  /** 进程起来就调：后台线程里依次准备引擎 → 证书校验 → 建核心（M3-android-engine.md 第 9 节） */
  fun init(context: Context) {
    if (::app.isInitialized) return
    app = context.applicationContext
    MediaSaver.init(app)
    scope.launch(Dispatchers.IO) { start() }
  }

  private fun start() {
    try {
      // 引擎：第一次打开（或 App 更新换了引擎）解压数据、设好子进程要的环境变量。失败也接着建核心：直链、M3U8 不靠它
      engine = runCatching { CaptaeEngine.prepare(app) }.onFailure { Log.e(TAG, "引擎准备失败", it) }.getOrNull()
      // 证书校验要在建 MobileCore 之前初始化（HTTP 客户端是建 Core 时建的）：系统证书校验，认用户装的证书。
      // 2026-11-24 用 0.1.1 时 Let's Encrypt 这类只给 CRL 的证书都被判成吊销（Android 禁明文，取不到 CRL），关了一阵；
      // 0.2.0 的 aar 自带网络安全配置，只给 CA 的 CRL 域名放开明文，取不到时库还是会报「已吊销」，由 CaptaeTls.notRevoked 再查一遍、放行。
      val tlsOk = if (USE_PLATFORM_TLS) runCatching { CaptaeTls.init(app) }.getOrDefault(false) else false
      val data = File(app.filesDir, "captae").apply { mkdirs() }
      // 下到一半、刚下完的文件先放在 App 自己的目录，下完再挪进 MediaStore（不要存储权限）
      val downloads = File(app.filesDir, "downloads").apply { mkdirs() }
      val lang = systemLanguage()
      val c = MobileCore(
        InitOptions(
          dataDir = data.path,
          downloadsDir = downloads.path,
          platform = Platform.ANDROID,
          language = lang,
          nativeLibDir = CaptaeEngine.nativeLibDir(app),
        ),
      )
      language = lang
      // App 里的网页：登录网站、读抖音（没有能用的 WebView 时不接，别的照常）
      runCatching { SiteWeb.start(app, c) }.onFailure { Log.w(TAG, "网页没接上", it) }
      core = c
      _settings.value = c.settings().also(SiteWeb::applyProxy)
      _jobs.value = c.jobs().associateBy { it.id }
      c.setListener(Listener)
      Log.i(TAG, "核心已启动：${c.info()} tls 初始化=$tlsOk 引擎=${engine?.let { "yt-dlp ${it.ytdlp}, 解压=${it.extracted}" }}")
      // 遥控电脑（REMOTE.md）：建在本机核心上
      RemoteRuntime.start(app, c)
      _ready.value = true
      // 素材库这时才查得到：让界面重查一次
      _libraryVersion.update { it + 1 }
      // 上次没存进 MediaStore 的（存的过程中 App 被结束了）补存
      scope.launch { MediaSaver.catchUp(c) }
      watchService()
      // 建核心的这一小会儿里系统语言正好换了：补上
      syncLanguage()
    } catch (e: Throwable) {
      // 核心自己报的错带着一句给人看的话（按当时的语言写的）；别的（库没装上这类）只有异常本身的说明
      _initError.value = (e as? MobileException.Failed)?.detail?.message?.takeIf { it.isNotBlank() } ?: e.message ?: e.toString()
      Log.e(TAG, "核心启动失败", e)
    }
  }

  /**
   核心库用哪种语言（docs/I18N.md 第 1 节的代码：zh-CN / zh-TW / en / ja / ko / es / fr / de）：和界面实际取到的字符串资源同一种，不在这里另判一遍。
   资源由系统照用户的语言列表挑（列表里第一种支持的；一种都不支持时是默认资源，英文），每种语言的 strings.xml 里 core_lang 写着自己的代码。
   另判会对不上：语言列表是「意大利语、中文」时界面取到的是中文，只看第一种语言判出来的却是英文，一屏里就混了两种。
   */
  private fun systemLanguage(): String = app.resources.getString(R.string.core_lang)

  /**
   进程活着时系统语言换了（[app.captae.app.CaptaeApplication.onConfigurationChanged] 调）：核心库跟着换。
   不换的话界面已经是新语言，核心之后生成的说法（出错的那一句、任务记录）还是旧语言，一屏里混着两种。
   已经生成的不会变（核心的 `setLanguage` 只管之后的）。核心还没建好时不用管：建的时候读的就是当时的语言。
   */
  fun syncLanguage() {
    val c = core ?: return
    val lang = systemLanguage()
    if (lang == language) return
    language = lang
    scope.launch(Dispatchers.IO) {
      runCatching { c.setLanguage(lang) }
        .onSuccess { Log.i(TAG, "核心的语言换成 $it") }
        .onFailure { Log.w(TAG, "换核心的语言失败", it) }
    }
  }

  // ------------------------------------------------------------------ 回调（Rust 后台线程）

  private object Listener : CoreListener {
    override fun onJob(job: MobileJob) {
      // debug 包把任务每次换状态写进日志（scripts/mobile/android-smoke.sh 看它），release 包不写
      if (BuildConfig.DEBUG && _jobs.value[job.id]?.state != job.state) Log.i(TAG, "任务 ${job.id} → ${job.state} ${job.failure?.let { "${it.code} ${it.raw.take(600)}" }.orEmpty()}")
      _jobs.update { it + (job.id to job) }
    }

    override fun onRemoved(id: ULong) {
      _jobs.update { it - id }
    }

    override fun onFinished(id: ULong, title: String, path: String, assetId: Long?) {
      // 存进 MediaStore（复制几百 MB 要几秒，不在回调线程上做）
      scope.launch {
        val c = core ?: return@launch
        if (assetId != null) MediaSaver.save(c, assetId, _jobs.value[id]?.thumb)
        // 图集（小红书图文、抖音图集）：path 是放着全部图的文件夹，assetId 是第一张，剩下的也一起存
        MediaSaver.saveGallery(c, path)
        // 封面、存放位置变了：任务卡（封面）和素材库都要重画
        _libraryVersion.update { it + 1 }
      }
    }

    override fun onLibrary() {
      _libraryVersion.update { it + 1 }
    }

    override fun onNotice(key: String, title: String, text: String) {
      _notice.value = title to text
    }

    override fun onResync() {
      val c = core ?: return
      _jobs.value = c.jobs().associateBy { it.id }
    }
  }

  // ------------------------------------------------------------------ 前台服务

  /** 有任务在跑 / 排队时开前台服务；服务自己看任务都停了就收起 */
  private fun watchService() {
    scope.launch {
      var wasActive = false
      jobs.collect { m ->
        val active = m.values.any { it.state == MobileJobState.RUNNING || it.state == MobileJobState.QUEUED }
        if (active && !wasActive) withContext(Dispatchers.Main) { DownloadService.start(app) }
        wasActive = active
      }
    }
  }

  // ------------------------------------------------------------------ 任务

  /** 加任务。失败（链接不对、组件缺失……）抛 [MobileException.Failed]，带错误码。核心可能还没建好的地方用 [addWhenReady] */
  fun add(o: AddOptions): MobileJob {
    val c = core ?: throw notReady()
    val j = c.add(o)
    _jobs.update { it + (j.id to j) }
    return j
  }

  /** 先等核心建好再加任务（界面上的「下载」都走这个：冷启动的头一两秒里核心还没好）。建不起来时抛错，带着原因 */
  suspend fun addWhenReady(o: AddOptions): MobileJob {
    if (!awaitReady()) throw notReady()
    return add(o)
  }

  fun act(id: ULong, a: MobileAction) {
    val c = core ?: return
    try {
      c.action(id, a)
    } catch (e: MobileException) {
      Log.w(TAG, "任务操作失败 $id $a", e)
    }
    // 取消、移除时核心会发 onRemoved；这里不抢先改，等事件
  }

  fun setVariant(id: ULong, index: Int) {
    runCatching { core?.setVariant(id, index.toUInt()) }.onFailure { Log.w(TAG, "选清晰度失败", it) }
  }

  fun chooseEntries(id: ULong, ids: List<String>) {
    runCatching { core?.chooseEntries(id, ids) }.onFailure { Log.w(TAG, "选条目失败", it) }
  }

  fun pauseAll() { core?.pauseAll() }
  fun resumeAll() { core?.resumeAll() }

  /** 清空已完成：完成的任务从列表里去掉（文件和素材都留着） */
  fun clearDone() {
    val c = core ?: return
    for (j in _jobs.value.values) if (j.state == MobileJobState.DONE) runCatching { c.action(j.id, MobileAction.REMOVE) }
  }

  fun jobLog(id: ULong) = core?.jobLog(id).orEmpty()

  /**
   读取信息（可取消：调 token.cancel()，马上返回 code = cancelled）。
   先等核心建好：原来核心没好时马上抛错，冷启动时分享进来的链接就被当成「读不到」
   */
  suspend fun probe(url: String, token: CancelToken): MobileProbe {
    if (!awaitReady()) throw notReady()
    val c = core ?: throw notReady()
    return c.probe(url, token)
  }

  // ------------------------------------------------------------------ 登录网站（ui/login）

  private val _loginRevision = MutableStateFlow(0)
  /** 登录、退出过一次就加一（「已登录的网站」据此重新读） */
  val loginRevision: StateFlow<Int> = _loginRevision.asStateFlow()

  /** 能不能在这台手机上登录：要有能用的 WebView */
  val canLogin: Boolean get() = SiteWeb.ready

  /** 这台手机上打不开登录页（没有能用的 WebView）：要登录的任务退回到「在电脑上下」「去配对」 */
  val noLogin: Boolean get() = SiteWeb.missing

  /** 打开哪个登录页。[site] 是网站代号（从设置里点的），或者给 [url]（失败的任务的链接）。不知道去哪登录时抛错，带着给人看的话 */
  fun loginPage(site: String?, url: String?, verify: Boolean): LoginPage = (core ?: throw notReady()).loginPage(site, url, verify)

  suspend fun loginSites(): List<LoginSite> = core?.loginSites().orEmpty()
  suspend fun loginMark(key: String): String? = core?.loginMark(key)

  /** 登录好了、验证做完了：等着这个网站的任务（加上 [job]）带上登录状态重试 */
  fun finishLogin(key: String, job: ULong?) {
    val c = core ?: return
    scope.launch {
      val n = c.loginDone(key, job)
      Log.i(TAG, "登录完成：$key，重试 $n 个任务")
      _loginRevision.update { it + 1 }
    }
  }

  /** 退出这个网站：网页存储里它的 cookies 删掉，核心也忘掉它 */
  suspend fun logout(key: String) {
    core?.logout(key)
    _loginRevision.update { it + 1 }
  }

  // ------------------------------------------------------------------ 素材库

  suspend fun library(kind: String?, search: String?, limit: Int, offset: Int): LibraryPage = withContext(Dispatchers.IO) {
    val c = core ?: return@withContext LibraryPage(emptyList(), 0u)
    c.library(LibraryQuery(kind = kind, search = search, limit = limit.toUInt(), offset = offset.toUInt()))
  }

  suspend fun asset(id: Long): MobileAsset? = withContext(Dispatchers.IO) { runCatching { core?.asset(id) }.getOrNull() }

  /** 这台手机上一条素材的逐句字幕（1.0；没有就是空的） */
  suspend fun cues(id: Long): List<Cue> = withContext(Dispatchers.IO) {
    runCatching { core?.cues(id, null)?.cues?.map { Cue(it.start, it.end, it.text) } }.getOrNull().orEmpty()
  }

  /** 删素材：素材库里去掉、核心那份文件删掉、MediaStore 里那份也删掉 */
  suspend fun deleteAsset(id: Long) = withContext(Dispatchers.IO) {
    val c = core ?: return@withContext
    MediaSaver.delete(id)
    runCatching { c.deleteAsset(id, true) }.onFailure { Log.w(TAG, "删素材失败", it) }
  }

  // ------------------------------------------------------------------ 设置

  fun saveSettings(s: MobileSettings) {
    val c = core ?: return
    try {
      _settings.value = c.setSettings(s).also(SiteWeb::applyProxy)
    } catch (e: MobileException) {
      Log.w(TAG, "存设置失败", e)
    }
  }

  fun info(): MobileInfo? = runCatching { core?.info() }.getOrNull()

  /** 下载引擎（yt-dlp）装没装上：:engine 模块把它放进原生库目录（lib*.so） */
  fun engineInstalled(): Boolean = File(CaptaeEngine.nativeLibDir(app), "libytdlp.so").exists()

  /**
   核心用不了时的错误。这一句会显示在输入卡、分享卡片下面，所以不写死英文：建不起来时是那一次的原因；
   还在建的时候（不等就调 [add] 的地方才遇得到）用词表里的「下载失败」
   */
  private fun notReady() = MobileException.Failed(
    MobileFailure(code = "tool", message = initError ?: app.getString(R.string.fail_generic), action = "repair", raw = initError.orEmpty(), site = null, reason = null, brief = null, startsAt = null),
  )

  val sdk: Int get() = Build.VERSION.SDK_INT
}
