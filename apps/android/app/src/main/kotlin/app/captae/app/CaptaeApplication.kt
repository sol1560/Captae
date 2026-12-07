package app.captae.app

import android.app.Application
import android.content.res.Configuration
import app.captae.app.core.CaptaeRuntime
import app.captae.app.ui.parts.Str

/** 进程一起来就建 Rust 核心（前台服务、分享进来的链接、界面都要用；App 被系统结束后再打开，核心会接着下没下完的） */
class CaptaeApplication : Application() {
  override fun onCreate() {
    super.onCreate()
    Str.res = resources
    Str.ctx = this
    CaptaeRuntime.init(this)
  }

  /**
   系统配置变了（进程活着时换了系统语言是其中一种）。Activity 自己接配置变化、不重建（清单里的 configChanges），
   所以「换了语言」要有一处听着：这里叫核心库跟着换。系统调这个方法之前已经把资源换成新配置的了，
   [CaptaeRuntime.syncLanguage] 读到的是新语言；语言没变的那些变化（转屏、字号）它什么都不做。
   放在 Application 上：只有前台服务在跑、没有界面的时候也收得到。
   */
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    CaptaeRuntime.syncLanguage()
  }
}
