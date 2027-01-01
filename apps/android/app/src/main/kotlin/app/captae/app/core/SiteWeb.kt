package app.captae.app.core

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Application
import android.content.Context
import android.net.http.SslError
import android.os.Bundle
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.content.edit
import androidx.webkit.CookieManagerCompat
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import androidx.webkit.UserAgentMetadata
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebStorageCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import app.captae.app.BuildConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.captae_mobile.CookieReply
import uniffi.captae_mobile.MobileCore
import uniffi.captae_mobile.MobileSettings
import uniffi.captae_mobile.PageTask
import uniffi.captae_mobile.WebCookie
import uniffi.captae_mobile.WebHost
import java.io.ByteArrayInputStream
import java.lang.ref.WeakReference
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.coroutines.resume

/**
 App 里的网页：登录网站、过人机验证（ui/login/LoginScreen.kt 那一页），和一块看不见的网页（读抖音的视频信息，
 crates/captae-core/src/webpage.rs）。两边用同一份网页存储，登录过、验证过的状态都在。
 Rust 那头是 crates/captae-mobile/src/web.rs 的 WebHost：下载时按网站读 cookies，退出时删掉。对应 iOS 的 Full/SiteWeb.swift。
 cookies 只交给本机的核心库，不写日志，不发给别的地方。
 */
object SiteWeb : WebHost {
  private const val TAG = "CaptaeWeb"
  private lateinit var app: Application
  private lateinit var core: MobileCore
  /** WebView 内核的主版本号（「143」），读不到是空的 */
  private var major = ""
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
  /** 读和删排成一队（退出以后紧接着读，读到的是删完的） */
  private val queue = Mutex()
  private var activity = WeakReference<Activity>(null)
  private val pages = HashMap<ULong, WebView>()

  /** 建好核心以后马上调（后台线程）。这台手机上没有能用的 WebView 就不接：不能登录、抖音读不了，别的照常 */
  fun start(context: Context, c: MobileCore) {
    val version = runCatching { WebViewCompat.getCurrentWebViewPackage(context)?.versionName }.getOrNull()
    if (version == null) { Log.w(TAG, "没有能用的 WebView"); missing = true; return }
    app = context.applicationContext as Application
    core = c
    major = version.substringBefore('.').takeIf { v -> v.isNotEmpty() && v.all { it.isDigit() } }.orEmpty()
    app.registerActivityLifecycleCallbacks(Watch)
    c.setWebHost(this, "")
    c.setWebChrome(major)
    Log.i(TAG, "网页已接上：WebView $version")
  }

  val ready: Boolean get() = ::core.isInitialized

  /** 这台手机上没有能用的 WebView（停用了、卸载了）：登录页打不开，别给「登录」 */
  @Volatile var missing = false
    private set

  // ------------------------------------------------------------------ 存储

  override fun cookies(reply: CookieReply) {
    scope.launch { queue.withLock { reply.done(runCatching { readAll() }.onFailure { Log.w(TAG, "读 cookies 失败", it) }.getOrDefault(emptyList())) } }
  }

  override fun clear(domains: List<String>) {
    scope.launch { queue.withLock { runCatching { clearAll(domains) }.onFailure { Log.w(TAG, "清网站数据失败", it) } } }
  }

  /** CookieManager 只能一个网址一个网址地查：每个域名查它自己和 www. 那一个（下载时请求的就是这两处） */
  private fun urlsOf(domain: String) = listOf("https://$domain/", "https://www.$domain/")

  /** 只在某个目录下用的 cookie（`Path=/members`）查首页查不到：登录时见过的，记下它们在哪（只有网址，没有 cookie 本身） */
  private val prefs by lazy { app.getSharedPreferences("web", Context.MODE_PRIVATE) }
  private fun deep(): Set<String> = prefs.getStringSet("paths", null).orEmpty()

  /** 登录、验证做完时调：[opened] 是这一次打开过的网址 */
  fun remember(opened: Collection<String>) {
    if (!ready) return
    runCatching {
      val cm = CookieManager.getInstance()
      val full = WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)
      val found = opened.flatMap { url ->
        val (host, path) = SiteCookies.place(url) ?: return@flatMap emptyList()
        if (full) CookieManagerCompat.getCookieInfo(cm, url).mapNotNull { SiteCookies.parse(it, host) }.filter { it.path != "/" }.map { "https://$host${it.path}" }
        // 老的 WebView 不说 cookie 是哪个目录的：比首页多出来的就是，记这一页的网址
        else if (SiteCookies.names(cm.getCookie("https://$host$path")) != SiteCookies.names(cm.getCookie("https://$host/"))) listOf("https://$host$path")
        else emptyList()
      }
      if (found.isNotEmpty()) prefs.edit { putStringSet("paths", deep() + found) }
    }.onFailure { Log.w(TAG, "记 cookie 的位置失败", it) }
  }

  private fun readAll(): List<WebCookie> {
    val cm = CookieManager.getInstance()
    val full = WebViewFeature.isFeatureSupported(WebViewFeature.GET_COOKIE_INFO)
    val out = LinkedHashMap<Triple<String, String, String>, WebCookie>()
    val more = deep()
    for (d in core.webDomains()) for (url in urlsOf(d) + more.filter { SiteCookies.under(it, d) }) {
      val host = SiteCookies.place(url)?.first ?: continue
      val found = if (full) CookieManagerCompat.getCookieInfo(cm, url).mapNotNull { SiteCookies.parse(it, host) }
      // 老的 WebView 只给「名字=值」：当成整个网站都能用的，交给 yt-dlp 时才发得出去
      else cm.getCookie(url)?.split("; ").orEmpty().mapNotNull { SiteCookies.parse(it, ".$d") }
      for (c in found) out[Triple(c.name, c.domain, c.path)] = c
    }
    return out.values.toList()
  }

  private suspend fun clearAll(domains: List<String>) {
    val cm = CookieManager.getInstance()
    for (d in domains) {
      if (WebViewFeature.isFeatureSupported(WebViewFeature.DELETE_BROWSING_DATA)) {
        // 这个网站的 cookies、本地存储、缓存一起删
        suspendCancellableCoroutine<Unit> { k -> WebStorageCompat.deleteBrowsingDataForSite(WebStorage.getInstance(), d) { if (k.isActive) k.resume(Unit) } }
        continue
      }
      for (url in urlsOf(d) + deep().filter { SiteCookies.under(it, d) }) {
        val (host, path) = SiteCookies.place(url) ?: continue
        for (name in SiteCookies.names(cm.getCookie(url))) for (p in SiteCookies.parents(path)) {
          cm.setCookie(url, "$name=; Path=$p; Max-Age=0")
          cm.setCookie(url, "$name=; Domain=.$d; Path=$p; Max-Age=0")
        }
        WebStorage.getInstance().deleteOrigin("https://$host")
      }
    }
    cm.flush()
    prefs.edit { putStringSet("paths", deep().filterNot { u -> domains.any { SiteCookies.under(u, it) } }.toSet()) }
  }

  // ------------------------------------------------------------------ 网页

  /**
   登录页和看不见的网页用同一种设置：同一份存储、同一个 User-Agent（下载时带的也是它，网站才认）。
   [phone]：照手机上的 Chrome 报，网站给手机版的网页（见 LoginScreen 的 PHONE_PAGES）
   */
  @SuppressLint("SetJavaScriptEnabled")
  fun make(context: Context, phone: Boolean = false): WebView {
    if (BuildConfig.DEBUG) WebView.setWebContentsDebuggingEnabled(true)
    val w = WebView(context)
    w.settings.apply {
      javaScriptEnabled = true
      domStorageEnabled = true
      allowFileAccess = false
      allowContentAccess = false
      setGeolocationEnabled(false)
      mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
      // 没写手机版式的网页按它自己的宽度排，再缩到看得全；可以两指放大
      useWideViewPort = true
      loadWithOverviewMode = true
      builtInZoomControls = true
      displayZoomControls = false
      if (major.isNotEmpty()) {
        userAgentString =
          if (phone) "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/$major.0.0.0 Mobile Safari/537.36"
          else core.webUserAgent()
        // 只换 User-Agent 的话，Client Hints 里报的还是 WebView，两边对不上
        if (WebViewFeature.isFeatureSupported(WebViewFeature.USER_AGENT_METADATA)) WebSettingsCompat.setUserAgentMetadata(this, hints(phone))
      }
      // 不在请求里带上 App 的包名（X-Requested-With）
      if (WebViewFeature.isFeatureSupported(WebViewFeature.REQUESTED_WITH_HEADER_ALLOW_LIST)) WebSettingsCompat.setRequestedWithHeaderOriginAllowList(this, emptySet())
    }
    CookieManager.getInstance().apply { setAcceptCookie(true); setAcceptThirdPartyCookies(w, true) }
    w.overScrollMode = View.OVER_SCROLL_NEVER
    return w
  }

  private fun hints(phone: Boolean): UserAgentMetadata {
    fun brand(name: String, v: String) = UserAgentMetadata.BrandVersion.Builder().setBrand(name).setMajorVersion(v).setFullVersion("$v.0.0.0").build()
    return UserAgentMetadata.Builder()
      .setBrandVersionList(listOf(brand("Chromium", major), brand("Google Chrome", major), brand("Not_A Brand", "24")))
      .setFullVersion("$major.0.0.0")
      .setPlatform(if (phone) "Android" else "Linux")
      .setPlatformVersion("")
      .setArchitecture(if (phone) "" else "x86")
      .setModel("")
      .setBitness(64)
      .setMobile(phone)
      .build()
  }

  /** 网页要去的地址只放行这几种：`intent:`、`snssdk1128:` 这类会跳出去打开别的 App 的都拦下 */
  fun allowed(url: String): Boolean = url.substringBefore(':').lowercase(Locale.ROOT) in setOf("http", "https", "about", "blob", "data")

  /** 设置里手动填的代理，网页也走它（登录 YouTube 和下载用同一条路）。地址写得不对时不换，网页照系统的走 */
  fun applyProxy(s: MobileSettings) {
    if (!ready || !WebViewFeature.isFeatureSupported(WebViewFeature.PROXY_OVERRIDE)) return
    scope.launch {
      runCatching {
        val pc = ProxyController.getInstance()
        val url = s.proxyUrl.trim()
        // Chromium 认 socks5://，不认 socks5h://（域名本来就交给代理解析）
        if (s.proxyMode == "manual" && url.isNotEmpty()) pc.setProxyOverride(ProxyConfig.Builder().addProxyRule(url.replace("socks5h://", "socks5://")).build(), Runnable::run) {}
        else pc.clearProxyOverride(Runnable::run) {}
      }.onFailure { Log.w(TAG, "网页的代理没设上", it) }
    }
  }

  // ------------------------------------------------------------------ 看不见的网页

  override fun openPage(task: PageTask) { scope.launch { runCatching { open(task) }.onFailure { Log.w(TAG, "打不开看不见的网页", it) } } }
  override fun closePage(id: ULong) { scope.launch { close(id) } }

  private fun open(task: PageTask) {
    val a = activity.get()?.takeIf { !it.isFinishing && !it.isDestroyed }
    val w = make(a ?: app)
    val block = task.block()
    w.webViewClient = object : WebViewClient() {
      // 在网页的后台线程上调。给一份空的脚本，不当成网络出错（网页会重试）
      override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
        val url = request.url.toString()
        if (block.none { it in url }) return null
        return WebResourceResponse("application/javascript", "utf-8", 200, "OK", mapOf("Access-Control-Allow-Origin" to "*"), ByteArrayInputStream(ByteArray(0)))
      }
      override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
        val url = request.url.toString()
        // 脚本把接住的内容放在地址里跳过来：收下，网页不动
        return task.take(url) || !allowed(url)
      }
      override fun onPageStarted(view: WebView, url: String, favicon: android.graphics.Bitmap?) {
        // 老的 WebView 不能在文档开头挂脚本：网页一开始就补上（可能晚一点点，脚本自己会防重复）
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) view.evaluateJavascript(task.script(), null)
      }
      override fun onReceivedSslError(view: WebView, handler: SslErrorHandler, error: SslError) = handler.cancel()
      // 网页的进程没了（内存不够）：收掉这一页。不接的话系统会把整个 App 一起结束
      override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean { close(task.id()); return true }
    }
    if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
      // 这个接口每一层框架都会挂，只要主框架的
      WebViewCompat.addDocumentStartJavaScript(w, "if (window === window.top) { ${task.script()} }", setOf("*"))
    }
    if (WebViewFeature.isFeatureSupported(WebViewFeature.MUTE_AUDIO)) WebViewCompat.setAudioMuted(w, true)
    // 没人看，图不用下：省流量，慢的手机上也快一点读到
    w.settings.loadsImagesAutomatically = false
    w.isFocusable = false
    w.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    pages[task.id()] = w
    // 照电脑上一个窗口的大小排（1280 × 800）。放在窗口最底下，被 App 自己的界面盖着；没有界面时（后台下载）不放，照样能跑脚本
    val d = app.resources.displayMetrics.density
    val (pw, ph) = (1280 * d).toInt() to (800 * d).toInt()
    val root = a?.findViewById<ViewGroup>(android.R.id.content)
    if (root != null) root.addView(w, 0, ViewGroup.LayoutParams(pw, ph))
    else {
      w.measure(View.MeasureSpec.makeMeasureSpec(pw, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(ph, View.MeasureSpec.EXACTLY))
      w.layout(0, 0, pw, ph)
    }
    w.loadUrl(task.url())
  }

  private fun close(id: ULong) { pages.remove(id)?.let(::dispose) }

  fun dispose(w: WebView) {
    w.stopLoading()
    (w.parent as? ViewGroup)?.removeView(w)
    w.destroy()
  }

  /** 记住现在的界面（看不见的网页要挂在它的窗口里）；界面没了，挂在上面的网页也收掉 */
  private object Watch : Application.ActivityLifecycleCallbacks {
    override fun onActivityCreated(a: Activity, state: Bundle?) { activity = WeakReference(a) }
    override fun onActivityStarted(a: Activity) { activity = WeakReference(a) }
    override fun onActivityResumed(a: Activity) {}
    override fun onActivityPaused(a: Activity) {}
    override fun onActivityStopped(a: Activity) {}
    override fun onActivitySaveInstanceState(a: Activity, out: Bundle) {}
    override fun onActivityDestroyed(a: Activity) {
      if (activity.get() === a) activity.clear()
      pages.filterValues { it.context === a }.keys.toList().forEach(::close)
    }
  }
}

/** 一条 cookie 的文字（`名字=值; domain=…; path=…; expires=…; secure; httponly`，CookieManagerCompat.getCookieInfo 给的）→ 核心要的样子 */
internal object SiteCookies {
  /** 网址 → 域名和路径（不带 ? 和 # 后面的），不是网页地址的不要 */
  fun place(url: String): Pair<String, String>? {
    val u = runCatching { java.net.URI(url.substringBefore('#').substringBefore('?')) }.getOrNull() ?: return null
    if (u.scheme?.lowercase(Locale.ROOT) !in setOf("http", "https")) return null
    return (u.host ?: return null).lowercase(Locale.ROOT) to u.rawPath.orEmpty().ifEmpty { "/" }
  }

  /** [url] 是不是 [domain] 或者它的子域名上的 */
  fun under(url: String, domain: String): Boolean = place(url)?.first.let { it == domain || it?.endsWith(".$domain") == true }

  /** `a=1; b=2` 里的名字 */
  fun names(line: String?): Set<String> = line?.split("; ").orEmpty().map { it.substringBefore('=') }.filter { it.isNotEmpty() }.toSet()

  /** 一个路径上的 cookie 可能写的 Path：`/a/b` → `/`、`/a`、`/a/`、`/a/b` */
  fun parents(path: String): List<String> = listOf("/") + path.indices.drop(1).filter { path[it] == '/' }.flatMap { listOf(path.take(it), path.take(it + 1)) } + listOf(path).filter { it != "/" && !it.endsWith("/") }

  /** [fallback]：没写 domain 时算哪个域名的（前面带点 = 子域名也能用） */
  fun parse(line: String, fallback: String): WebCookie? {
    val parts = line.split(';')
    val first = parts[0].trim()
    val name = first.substringBefore('=').trim()
    if (name.isEmpty() || '=' !in first) return null
    var domain = fallback
    var path = "/"
    var secure = false
    var httpOnly = false
    var expires: Long? = null
    for (p in parts.drop(1)) {
      val v = p.substringAfter('=', "").trim()
      when (p.substringBefore('=').trim().lowercase(Locale.ROOT)) {
        "domain" -> if (v.isNotEmpty()) domain = v
        "path" -> if (v.isNotEmpty()) path = v
        "secure" -> secure = true
        "httponly" -> httpOnly = true
        "expires" -> expires = runCatching { ZonedDateTime.parse(v, DateTimeFormatter.RFC_1123_DATE_TIME).toEpochSecond() }.getOrNull()
      }
    }
    return WebCookie(name = name, value = first.substringAfter('='), domain = domain, path = path, secure = secure, httpOnly = httpOnly, expires = expires)
  }
}
