package app.captae.app.ui.login

import android.graphics.Bitmap
import android.net.Uri
import android.net.http.SslError
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.SslErrorHandler
import android.webkit.WebChromeClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.zIndex
import app.captae.app.R
import app.captae.app.core.CaptaeRuntime
import app.captae.app.core.SiteWeb
import app.captae.app.demo.Screen
import app.captae.app.ui.parts.str
import app.captae.glass.R as GlassR
import app.captae.glass.controls.BodySemibold
import app.captae.glass.controls.GlassCapsule
import app.captae.glass.controls.GlassNavButton
import app.captae.glass.controls.ProgressBar
import app.captae.glass.controls.SecondaryButton
import app.captae.glass.core.GlassBox
import app.captae.glass.icons.Sym
import app.captae.glass.nav.NavBarMetrics
import app.captae.glass.theme.CaptaeType
import app.captae.glass.theme.Palette
import app.captae.glass.theme.Text
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import uniffi.captae_mobile.LoginPage

// 登录网站、过人机验证（对应 iOS 的 Full/SiteLogin.swift）。登录页是网站自己的页面，标题下面一直写着现在开的是哪个网址。
// 登录好了自己看得出来的网站（YouTube、B 站……，核心库的 login::SITES）登录好就关上、任务带着登录状态重试；
// 看不出来的（别的网站、人机验证）做完了点「完成」。

/**
 用手机版登录页的网站。B 站的电脑版登录页有 1100 点宽，手机上先看到的是一张要用手机扫的二维码；手机版是手机号和密码。
 别的网站的登录页自己会按宽度排，照旧和下载时报同一个 User-Agent
 */
private val PHONE_PAGES = setOf("bilibili")

/** 登录页的网页，和它现在开的网址 */
private class LoginWeb(context: android.content.Context, private val page: LoginPage, verify: Boolean, private val opened: MutableSet<String>) {
  val view: WebView = SiteWeb.make(context, phone = !verify && page.key in PHONE_PAGES)
  var host by mutableStateOf(Uri.parse(page.url).host.orEmpty())
  /** 1 = 开好了 */
  var progress by mutableFloatStateOf(0f)
  var failed by mutableStateOf<String?>(null)
  var canGoBack by mutableStateOf(false)
  /** 网页的进程没了（内存不够）：这个 WebView 不能再用，换一个 */
  var gone by mutableStateOf(false)

  init {
    view.webViewClient = object : WebViewClient() {
      override fun shouldOverrideUrlLoading(v: WebView, request: WebResourceRequest) = !SiteWeb.allowed(request.url.toString())
      override fun onPageStarted(v: WebView, url: String, favicon: Bitmap?) { host = Uri.parse(url).host ?: host }
      override fun doUpdateVisitedHistory(v: WebView, url: String, isReload: Boolean) {
        opened += url
        host = Uri.parse(url).host ?: host
        canGoBack = v.canGoBack()
      }
      override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
        if (request.isForMainFrame) failed = error.description?.toString().orEmpty()
      }
      override fun onReceivedSslError(v: WebView, handler: SslErrorHandler, error: SslError) {
        handler.cancel()
        if (error.url == v.url) failed = error.toString().substringBefore('\n')
      }
      override fun onRenderProcessGone(v: WebView, detail: RenderProcessGoneDetail): Boolean { gone = true; return true }
    }
    view.webChromeClient = object : WebChromeClient() {
      override fun onProgressChanged(v: WebView, p: Int) { progress = p / 100f }
    }
    reload()
  }

  fun reload() {
    failed = null
    view.loadUrl(page.url)
  }
}

@Composable
fun LoginScreen(screen: Screen.SiteLogin, onClose: () -> Unit) {
  val page = screen.page
  val scope = rememberCoroutineScope()
  var finishing by remember { mutableStateOf(false) }
  // 这一次打开过的网址：登录状态可能只放在其中某个目录下
  val opened = remember { mutableSetOf(page.url) }
  val finish: () -> Unit = {
    if (!finishing) {
      finishing = true
      CookieManager.getInstance().flush()
      SiteWeb.remember(opened)
      // 重试任务放在 App 自己的协程里：这一页关掉了也接着做完
      CaptaeRuntime.finishLogin(page.key, screen.job)
      onClose()
    }
  }
  // 网页的进程没了就换一个新的重新开
  var round by remember { mutableIntStateOf(0) }
  Box(Modifier.fillMaxSize().background(Palette.paper)) {
    key(round) {
      val context = androidx.compose.ui.platform.LocalContext.current
      val web = remember { LoginWeb(context, page, screen.verify, opened) }
      DisposableEffect(web) { onDispose { SiteWeb.dispose(web.view) } }
      LaunchedEffect(web.gone) { if (web.gone) round++ }
      BackHandler(enabled = web.canGoBack) { web.view.goBack() }
      LoginFrame(screen, web, onClose, finish)
    }
  }
  // 每秒看一次登录好没有。原来就登录着（失效了重新登录）的，看登录状态换没换
  LaunchedEffect(page.key) {
    if (!page.detects) return@LaunchedEffect
    val before = CaptaeRuntime.loginMark(page.key)
    while (true) {
      delay(1000)
      val now = CaptaeRuntime.loginMark(page.key)
      if (now == null || now == before) continue
      // 网站在登录成功的那几下跳转里还在写别的 cookies，等它写完
      delay(2000)
      scope.launch { finish() }
      break
    }
  }
}

@Composable
private fun LoginFrame(screen: Screen.SiteLogin, web: LoginWeb, onClose: () -> Unit, onDone: () -> Unit) {
  val page = screen.page
  // 网页不放进玻璃的取样层（按钮下面只有底色），所以标题栏不透明、网页从它下面开始
  GlassBox(Modifier.fillMaxSize(), background = Palette.paper, content = { Box(Modifier.fillMaxSize()) }) {
    Column(Modifier.fillMaxSize()) {
      // 标题栏画在网页上面：WebView 刚打开、还没排好版时会画到自己的范围外面，把标题栏盖成一片白。
      // 不能用 clipToBounds 挡：页面滑进来的头一帧它的可见范围是空的，系统画 WebView 时会空指针，整个 App 闪退（Android 17 上碰到）
      Column(Modifier.fillMaxWidth().zIndex(1f).background(Palette.paper).statusBarsPadding()) {
        Box(Modifier.fillMaxWidth().padding(top = NavBarMetrics.rowTopGap).height(NavBarMetrics.rowHeight).padding(horizontal = NavBarMetrics.sidePadding)) {
          GlassNavButton(Sym.xmark, contentDescription = str(GlassR.string.glass_close), onClick = onClose, modifier = Modifier.align(Alignment.CenterStart))
          Column(Modifier.align(Alignment.Center).padding(horizontal = 84.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
              if (screen.verify) str(R.string.login_verify_title) else str(R.string.login_title, page.name),
              style = BodySemibold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() },
            )
            Text(web.host, style = CaptaeType.caption, color = Palette.ink3, maxLines = 1, overflow = TextOverflow.StartEllipsis)
          }
          GlassCapsule(Modifier.align(Alignment.CenterEnd), onClick = onDone, height = 44.dp, horizontalPadding = 16.dp) { Text(str(GlassR.string.glass_done), style = BodySemibold, maxLines = 1) }
        }
        Text(
          str(if (page.detects) R.string.login_hint_auto else if (screen.verify) R.string.login_hint_verify else R.string.login_hint_done),
          style = CaptaeType.footnote, color = Palette.ink2,
          modifier = Modifier.fillMaxWidth().padding(horizontal = NavBarMetrics.sidePadding, vertical = 10.dp),
        )
      }
      Box(Modifier.fillMaxWidth().weight(1f).navigationBarsPadding().imePadding()) {
        AndroidView(factory = { web.view }, modifier = Modifier.fillMaxSize())
        if (web.progress < 1f && web.failed == null) ProgressBar(web.progress, Modifier.align(Alignment.TopCenter))
        web.failed?.let { why ->
          Column(
            Modifier.fillMaxSize().background(Palette.paper).padding(32.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
          ) {
            Text(str(R.string.login_page_failed), style = BodySemibold)
            if (why.isNotEmpty()) Text(why, style = CaptaeType.footnote, color = Palette.ink3, textAlign = TextAlign.Center)
            SecondaryButton(str(R.string.job_retry), onClick = { web.reload() })
          }
        }
      }
    }
  }
}
