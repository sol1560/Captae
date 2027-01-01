package app.captae.app

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import app.captae.app.core.CaptaeRuntime
import app.captae.app.core.DownloadService
import app.captae.app.core.RemoteRuntime
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.flow.first
import app.captae.app.demo.DemoData
import app.captae.app.demo.Scene
import app.captae.app.demo.ShareMode
import app.captae.app.demo.Sheet
import app.captae.app.ui.parts.Str
import kotlinx.coroutines.launch
import uniffi.captae_mobile.MobileJobState

/**
 唯一的 Activity：铺满全屏（状态栏、导航条透明，内容和玻璃画到边上），整个界面是 Compose。
 - 平常接 Rust 核心的真数据（[CaptaeRuntime]）。
 - debug 包加启动参数 `captaeDemo=<编号>-<状态>`（如 `01-list`）：全是演示数据，跳到某一页的某个状态截设计稿，见 [Scene]。release 包不认这个参数，也不带演示数据（[DemoData]）。
 - 别的 App 分享进来的链接（ACTION_SEND text/plain）：弹分享卡片，读取这条链接。一条分享只处理一次，见 [apply]。
 - 第一次有任务开始下载时（Android 13+）问一次通知权限：前台服务的进度通知要它（不给也照样下，只是通知栏看不到进度）。
 - 这一版只保证手机竖屏（docs/DESIGN.md 第 18 节）：清单里锁了竖屏，转屏、屏幕大小、深浅色、字号、语言、键盘这些配置变化都自己接（configChanges），
   Activity 不重建，界面状态留着，Compose 自己重组（语言怎么跟着换见 [CaptaeApp]）。别的原因系统还是会重建它（进程被回收后从最近任务回来），
   那时界面回到起始状态，但不会把上一次的分享卡片再弹一遍。
 */
class MainActivity : ComponentActivity() {
  private val scene = mutableStateOf(Scene(computer = app.captae.app.demo.ComputerMode.None))
  private val demo = mutableStateOf(false)
  /** 第几次从别的 App 分享进来：同一条链接再分享一次时 scene 一模一样，靠它让界面知道是新的一次 */
  private val launch = mutableIntStateOf(0)
  private val askNotify = registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

  override fun onCreate(savedInstanceState: Bundle?) {
    // 只做浅色（同桌面端）：状态栏、导航条用深色图标
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.light(android.graphics.Color.TRANSPARENT, android.graphics.Color.TRANSPARENT),
    )
    super.onCreate(savedInstanceState)
    // 不在界面里取字用的 res。配置变了 Activity 不重建（清单里的 configChanges），系统是在这同一个 Resources 上换成新配置的，不用再设
    Str.res = resources
    // savedInstanceState 不为空 = 这个 Activity 是系统重建出来的，带来的 intent 是上一次的，里面的分享已经处理过
    apply(intent, restored = savedInstanceState != null, creating = true)
    setContent { CaptaeApp(scene.value, demo.value, launch.intValue) }
    debugAdd(intent, savedInstanceState != null)
    lifecycleScope.launch {
      repeatOnLifecycle(Lifecycle.State.STARTED) {
        // 回到前台：被 Android 15 的额度停掉的前台服务再开一次（回到前台额度恢复）
        DownloadService.startIfActive(this@MainActivity)
        // 遥控电脑：前台连上配对过的电脑、开始找附近的；到后台断开（REMOTE.md 第 1 节）。核心第一次启动要等引擎准备好
        CaptaeRuntime.readyFlow.first { it }
        RemoteRuntime.foreground()
        try {
          awaitCancellation()
        } finally {
          RemoteRuntime.background()
          // 正在详情里放着的：到后台就暂停（这一版没有后台播放）
          app.captae.app.play.Stage.background()
        }
      }
    }
    lifecycleScope.launch {
      repeatOnLifecycle(Lifecycle.State.STARTED) {
        CaptaeRuntime.jobs.collect { m -> if (m.values.any { it.state == MobileJobState.RUNNING }) maybeAskNotify() }
      }
    }
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    apply(intent, restored = false, creating = false)
    debugAdd(intent, restored = false)
  }

  /** debug 包的启动参数 `captaeAdd=<链接>`：直接加一个任务（脚本实测用，同 iOS 的 `-captaeAdd`）。release 包不认 */
  private fun debugAdd(intent: Intent?, restored: Boolean) {
    if (!BuildConfig.DEBUG || restored) return
    val url = intent?.getStringExtra("captaeAdd") ?: return
    lifecycleScope.launch {
      runCatching { CaptaeRuntime.addWhenReady(app.captae.app.ui.addOptions(url, app.captae.app.ui.downloads.FmtChoice.Best, null)) }
        .onFailure { android.util.Log.w("Captae", "captaeAdd 失败", it) }
    }
  }

  /**
   按启动它的 intent 定界面的起始状态。[creating]：是在 onCreate 里（Activity 刚建出来），不是运行中新来的 intent。
   - 分享进来的链接只处理一次。系统会把建这个 Activity 时的那个 intent 原样再给一遍，这几种情况里面那条分享上一次已经处理过，不再弹分享卡片：
     1. [restored]：Activity 是带着存下的状态重建的（进程在后台被回收后从最近任务回来）；
     2. intent 带着 FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY：Activity 已经结束、又从最近任务重开；
     3. 进程是在前台没的（闪退、装了新版），系统没来得及存状态，再打开时既没有存下的状态也没有上面那个标记，
        给的还是当初那个分享 intent（实测带的文字有时已经被去掉）。这种靠自己记：处理「建 Activity 时带来的分享」时把所在的任务编号记下来
        （[shareHandledAtLaunch]），同一个任务里再建 Activity 时又拿到它，就是重放。
     运行中新来的分享（onNewIntent）每次都是新的，不受这几条管。
     处理完把 Activity 记着的 intent 换成普通的启动 intent：配置变化之类的重建带的是 setIntent 设的这一个，拿到的就不是那条分享了。
   - 不是分享、也不是演示参数（点图标回来、点通知进来）：界面留在原来的样子。原来每来一个 intent 都照它重定一次起始状态，
     分享过一次以后再点图标回来，整个界面会被重置。
   */
  private fun apply(intent: Intent?, restored: Boolean, creating: Boolean) {
    // 演示的启动参数只有 debug 包认（release 包里 DemoData 是空的那一份，launchId 恒为 null）
    val demoId = DemoData.launchId(intent)
    val send = intent?.action == Intent.ACTION_SEND
    val shared = if (intent != null && send && intent.type == "text/plain") sharedLink(intent) else null
    val replayed = restored || (intent != null && intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) ||
      (creating && send && shareHandledAtLaunch(shared))
    when {
      demoId != null -> {
        demo.value = true
        scene.value = DemoData.scene(demoId)
      }
      send && !replayed -> {
        demo.value = false
        scene.value = Scene(sheet = Sheet.Share(ShareMode.Reading, shared.orEmpty()), downloads = app.captae.app.demo.DownloadsMode.List)
        launch.intValue++
        if (creating) getSharedPreferences("ui", MODE_PRIVATE).edit { putInt("shareTask", taskId); putInt("shareLink", shared.orEmpty().hashCode()) }
        setIntent(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).setClass(this, MainActivity::class.java))
      }
      // 从演示数据回到真数据（debug 包里上一次是带演示参数启动的）
      demo.value -> {
        demo.value = false
        scene.value = Scene(computer = app.captae.app.demo.ComputerMode.None)
      }
      else -> {}
    }
  }

  override fun onDestroy() {
    // 正常结束（Android 11 及以下按返回键退出）：这个任务里那条分享到此为止，记号清掉。之后再有分享进来、又建在同一个任务里，
    // 就不会被 [shareHandledAtLaunch] 当成重放。进程被杀时走不到这里，记号留着，正是要靠它的那种情况
    if (isFinishing) getSharedPreferences("ui", MODE_PRIVATE).edit { remove("shareTask"); remove("shareLink") }
    super.onDestroy()
  }

  /**
   建 Activity 时带来的这条分享，在这个任务里是不是已经处理过（见 [apply] 的第 3 种情况）。
   记的是任务编号和链接的散列（不存链接本身）：编号对得上、链接也是那一条（或者文字已经被系统去掉了）才算处理过。
   一次新的分享要么是运行中来的（不走这里），要么建在一个新的任务里（编号不一样）；Activity 正常结束时记号就清了（[onDestroy]）。
   */
  private fun shareHandledAtLaunch(link: String?): Boolean {
    val prefs = getSharedPreferences("ui", MODE_PRIVATE)
    if (prefs.getInt("shareTask", -1) != taskId) return false
    return link.isNullOrEmpty() || link.hashCode() == prefs.getInt("shareLink", 0)
  }

  /** 分享进来的文字里找第一条链接（很多 App 分享的是「标题 + 链接」） */
  private fun sharedLink(intent: Intent): String? {
    val text = intent.getStringExtra(Intent.EXTRA_TEXT)?.trim() ?: return null
    return Regex("""https?://\S+""").find(text)?.value?.trimEnd('.', ',', '，', '。', ')', '）') ?: text.takeIf { looksLikeLink(it) }
  }

  private fun maybeAskNotify() {
    if (Build.VERSION.SDK_INT < 33) return
    if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) return
    val prefs = getSharedPreferences("ui", MODE_PRIVATE)
    if (prefs.getBoolean("askedNotify", false)) return
    prefs.edit { putBoolean("askedNotify", true) }
    askNotify.launch(Manifest.permission.POST_NOTIFICATIONS)
  }
}
