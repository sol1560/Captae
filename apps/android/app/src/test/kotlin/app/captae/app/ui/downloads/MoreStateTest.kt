package app.captae.app.ui.downloads

import app.captae.app.model.DownloadItem
import app.captae.app.model.Engine
import app.captae.app.model.Job
import app.captae.app.model.JobState
import app.captae.app.model.Phase
import app.captae.app.model.Where
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 右上角「更多」里「全部暂停 / 全部继续」「清空已完成」是什么样（[MoreState.of]）。这三项只管这台手机上的任务，
 所以电脑上有什么都不该影响它们。
 */
class MoreStateTest {
  private var next = 1L
  private fun job(state: JobState) =
    Job(id = next++, title = "t", src = "", url = "https://example.com", eng = Engine.YtDlp, fmt = "", state = state, phase = if (state == JobState.Done) Phase.Done else Phase.Dl)

  private fun phone(state: JobState) = DownloadItem(job(state), Where.Phone)
  private fun mac(state: JobState) = DownloadItem(job(state), Where.Computer, device = "A")

  @Test fun `什么任务都没有：全部暂停和清空已完成都点不了`() {
    assertEquals(MoreState(resume = false, canPause = false, canClear = false), MoreState.of(emptyList()))
  }

  @Test fun `手机上有在跑的或排队的：全部暂停`() {
    assertEquals(MoreState(resume = false, canPause = true, canClear = false), MoreState.of(listOf(phone(JobState.Run))))
    assertEquals(MoreState(resume = false, canPause = true, canClear = false), MoreState.of(listOf(phone(JobState.Queue), phone(JobState.Pause))))
  }

  @Test fun `手机上只剩暂停着的：全部继续`() {
    assertEquals(MoreState(resume = true, canPause = false, canClear = false), MoreState.of(listOf(phone(JobState.Pause), phone(JobState.Failed))))
  }

  @Test fun `手机上有下完的才清得了`() {
    assertEquals(MoreState(resume = false, canPause = false, canClear = true), MoreState.of(listOf(phone(JobState.Done))))
    assertEquals(MoreState(resume = true, canPause = false, canClear = true), MoreState.of(listOf(phone(JobState.Done), phone(JobState.Pause))))
  }

  @Test fun `电脑上的任务不算：原来手机上没有任务、电脑上有暂停着的，菜单里是点了没用的全部继续`() {
    assertEquals(MoreState(resume = false, canPause = false, canClear = false), MoreState.of(listOf(mac(JobState.Pause), mac(JobState.Done))))
    // 电脑上在下、手机上都暂停了：能做的是把手机上的继续
    assertEquals(MoreState(resume = true, canPause = false, canClear = false), MoreState.of(listOf(mac(JobState.Run), phone(JobState.Pause))))
    // 电脑上都暂停了、手机上在下：能做的是把手机上的暂停
    assertEquals(MoreState(resume = false, canPause = true, canClear = false), MoreState.of(listOf(mac(JobState.Pause), phone(JobState.Run))))
  }

  @Test fun `等电脑上线的不算手机上的`() {
    val waiting = DownloadItem(job(JobState.Queue), Where.Computer, device = "A", pendingId = 5)
    assertEquals(MoreState(resume = false, canPause = false, canClear = false), MoreState.of(listOf(waiting)))
  }
}
