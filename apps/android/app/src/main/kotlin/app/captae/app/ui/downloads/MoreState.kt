package app.captae.app.ui.downloads

import app.captae.app.model.DownloadItem
import app.captae.app.model.JobState
import app.captae.app.model.Where

/**
 右上角「更多」菜单里那几项现在是什么样。纯计算（app/src/test 里有例子）。

 「全部暂停」「全部继续」「清空已完成」调的都是这台手机自己的核心（`pauseAll` / `resumeAll`、逐个移除下完的），管不到电脑和服务器上的任务，
 所以只按手机上的任务算，和核心里这几个动作认的状态一样：
 - 全部暂停管「在跑的、排队的」，全部继续管「暂停着的」；
 - 手机上有暂停着的、没有在跑和排队的：第一项是「全部继续」；别的时候是「全部暂停」，手机上没有可暂停的就点不了；
 - 「清空已完成」在手机上有下完的任务时才点得了。
 下载条上的「全部暂停了 · 3 个」是另一回事：它说的是所有设备的状态（[BarState]），不是这几个动作管得到的范围。
 */
data class MoreState(
  /** 第一项是「全部继续」（否则是「全部暂停」） */
  val resume: Boolean,
  /** 第一项是「全部暂停」时点不点得了 */
  val canPause: Boolean,
  /** 「清空已完成」点不点得了 */
  val canClear: Boolean,
) {
  companion object {
    fun of(items: List<DownloadItem>): MoreState {
      // 等电脑上线的那种（pendingId）算在电脑名下，这里本来就筛掉了
      val phone = items.filter { it.where == Where.Phone }
      val pausable = phone.any { it.job.state == JobState.Run || it.job.state == JobState.Queue }
      val paused = phone.any { it.job.state == JobState.Pause }
      return MoreState(resume = !pausable && paused, canPause = pausable, canClear = phone.any { it.job.state == JobState.Done })
    }
  }
}
