package app.captae.app.ui.computer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** 「从图片识别」解码前把大图缩多少（[sampleSizeFor]）：最长边缩到上限以内，倍数是 2 的整数次幂里最小的够用的那个 */
class QrSampleTest {
  @Test fun `不超过上限的不缩`() {
    for (side in listOf(1, 640, 1999, 2000)) assertEquals(side.toString(), 1, sampleSizeFor(side, 2000))
  }

  @Test fun `超过上限的缩到上限以内`() {
    assertEquals(2, sampleSizeFor(2001, 2000))
    assertEquals(2, sampleSizeFor(4000, 2000))
    // 按整除算：4001 缩 2 倍是 2000 出头，差的那半个像素不计较；4002 才再缩一档
    assertEquals(2, sampleSizeFor(4001, 2000))
    assertEquals(4, sampleSizeFor(4002, 2000))
    // 一亿像素的相机照片（12000 × 9000）：缩 8 倍，剩 1500 × 1125
    assertEquals(8, sampleSizeFor(12000, 2000))
  }

  @Test fun `倍数总是 2 的幂，缩完不超过上限、也不多缩一档`() {
    for (side in listOf(2001, 3000, 5000, 9999, 16384, 40000)) {
      val s = sampleSizeFor(side, 2000)
      assertTrue("$side → $s 不是 2 的幂", s > 0 && s and (s - 1) == 0)
      assertTrue("$side → $s 缩完还超", side / s <= 2000)
      assertTrue("$side → $s 多缩了一档", side / (s / 2) > 2000)
    }
  }

  @Test fun `读不出尺寸时（-1）当成不用缩`() {
    assertEquals(1, sampleSizeFor(-1, 2000))
    assertEquals(1, sampleSizeFor(0, 2000))
  }
}
