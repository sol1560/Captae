package app.captae.app.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 任务详情找「同一个任务」（[DownloadItem.sameJob]）。手机和每台电脑的任务编号各自从 1 起，会撞号：
 光比编号的话，配了两台电脑时点后面那台的任务卡，详情和暂停、取消都落到前面那台同编号的任务上。
 */
class SameJobTest {
  private fun job(id: Long, title: String = "t") =
    Job(id = id, title = title, src = "", url = "https://example.com/$id", eng = Engine.YtDlp, fmt = "", state = JobState.Run, phase = Phase.Dl)

  private fun onPhone(id: Long) = DownloadItem(job(id), Where.Phone)
  private fun onMac(device: String, id: Long, title: String = "t") = DownloadItem(job(id, title), Where.Computer, device = device)
  /** 等电脑上线的一条：任务编号是界面自己编的负数（-队列 id - 1），真的身份是队列里的 id */
  private fun waiting(device: String, pending: Long) = DownloadItem(job(-pending - 1), Where.Computer, device = device, pendingId = pending)

  @Test fun `同一台设备上编号一样才是同一个`() {
    assertTrue(onPhone(3).sameJob(onPhone(3)))
    assertFalse(onPhone(3).sameJob(onPhone(4)))
    assertTrue(onMac("A", 3).sameJob(onMac("A", 3)))
    assertFalse(onMac("A", 3).sameJob(onMac("A", 4)))
  }

  @Test fun `内容变了还是同一个（进度、标题跟着最新的换）`() {
    assertTrue(onMac("A", 3, "正在读取标题…").sameJob(onMac("A", 3, "Sintel")))
  }

  @Test fun `两台电脑上编号一样的不是同一个`() {
    assertFalse(onMac("A", 3).sameJob(onMac("B", 3)))
  }

  @Test fun `手机和电脑上编号一样的不是同一个`() {
    assertFalse(onPhone(3).sameJob(onMac("A", 3)))
    assertFalse(onMac("A", 3).sameJob(onPhone(3)))
  }

  @Test fun `等电脑上线的比队列里的编号`() {
    assertTrue(waiting("A", 7).sameJob(waiting("A", 7)))
    assertFalse(waiting("A", 7).sameJob(waiting("A", 8)))
    assertFalse(waiting("A", 7).sameJob(waiting("B", 7)))
    // 等上线的和已经在电脑上的不是一回事，哪怕数字凑巧一样
    assertFalse(waiting("A", 7).sameJob(onMac("A", 7)))
    assertFalse(onMac("A", -8).sameJob(waiting("A", 7)))
  }

  @Test fun `在一串任务里找得到的是那一台的`() {
    val items = listOf(onMac("A", 1), onMac("A", 2), onMac("B", 1), onMac("B", 2), onPhone(1), onPhone(2))
    val snap = onMac("B", 2)
    assertEquals("B", items.firstOrNull { it.sameJob(snap) }?.device)
    assertNull(items.firstOrNull { it.sameJob(onMac("C", 1)) })
    assertEquals(Where.Phone, items.firstOrNull { it.sameJob(onPhone(1)) }?.where)
  }
}
